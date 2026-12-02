const TERMS: &str = "\u{3002}\u{ff01}\u{ff1f}.!?؟؛;…";
const CLOSERS: &str = "\"'»”’)]}";
const SOFT: &str = "،,;:";
const MIN_CHARS: usize = 14;
const MIN_FIRST: usize = 6;
const MAX_CHARS: usize = 200;
const SOFT_FIRST: usize = 90;
const ABBREVIATIONS: &[&str] = &["mr","mrs","ms","dr","prof","sr","jr","vs","etc","st","no","fig","inc","ltd","co","approx","e.g","i.e","u.s","a.m","p.m"];

pub struct StreamSplitter { buf: String, carry: String, first: bool }
impl Default for StreamSplitter { fn default() -> Self { Self::new() } }
impl StreamSplitter {
    pub fn new() -> Self { Self { buf: String::new(), carry: String::new(), first: true } }
    pub fn push(&mut self, delta: &str) -> Vec<String> { self.buf.push_str(delta); self.drain(false) }
    pub fn flush(&mut self) -> Vec<String> {
        let mut out = self.drain(true);
        let rest = format!("{} {}", self.carry, self.buf).trim().to_owned();
        self.buf.clear(); self.carry.clear();
        if !rest.is_empty() { out.push(rest); self.first = false; }
        out
    }
    fn is_abbrev(text: &str, dot_byte: usize) -> bool {
        use regex::Regex;
        use std::sync::OnceLock;
        static ABBREV:OnceLock<Regex>=OnceLock::new();
        let rx=ABBREV.get_or_init(||Regex::new(r"([A-Za-z](?:\.[A-Za-z])*)$").expect("static abbreviation regex"));
        let Some(captures)=rx.captures(&text[..dot_byte]) else{return false;};
        let token=captures.get(1).map(|m|m.as_str().to_ascii_lowercase()).unwrap_or_default();
        ABBREVIATIONS.contains(&token.as_str())
    }
    fn boundary(&self, text: &str, final_chunk: bool) -> Option<usize> {
        let chars: Vec<(usize,char)> = text.char_indices().collect();
        let mut i = 0;
        while i < chars.len() {
            let (byte,ch) = chars[i];
            if ch == '\n' { return Some(byte + 1); }
            if TERMS.contains(ch) {
                let mut j = i + 1;
                while j < chars.len() && (TERMS.contains(chars[j].1) || CLOSERS.contains(chars[j].1)) { j += 1; }
                if j >= chars.len() { return if final_chunk { Some(text.len()) } else { None }; }
                let next = chars[j].1;
                if next.is_whitespace() {
                    if ch == '.' && j == i + 1 && Self::is_abbrev(text, byte) { i = j; continue; }
                    return Some(chars[j].0);
                }
                i = j; continue;
            }
            i += 1;
        }
        None
    }
    fn soft_cut(&self, text: &str) -> Option<usize> {
        let total = self.carry.chars().count() + text.chars().count();
        if self.first && total >= SOFT_FIRST {
            let prefix: String = text.chars().take(140).collect();
            if let Some((i,ch)) = prefix.char_indices().filter(|(_,c)| *c == '،' || *c == ',').last() {
                let cut = i + ch.len_utf8();
                if prefix[..cut].chars().count() >= 26 { return Some(cut); }
            }
        }
        if total > MAX_CHARS {
            let budget = MAX_CHARS.saturating_sub(self.carry.chars().count()).max(MIN_CHARS);
            let window: String = text.chars().take(budget).collect();
            let mut cut = window.char_indices().filter(|(_,c)| SOFT.contains(*c)).map(|(i,c)| i+c.len_utf8()).last();
            if cut.map(|v| window[..v].chars().count() < MIN_CHARS/2).unwrap_or(true) {
                cut = window.rfind(' ').map(|i| i+1);
            }
            return Some(cut.filter(|v| *v > 0).unwrap_or(window.len()));
        }
        None
    }
    fn drain(&mut self, final_chunk: bool) -> Vec<String> {
        let mut out = Vec::new();
        while !self.buf.is_empty() {
            let pos = self.boundary(&self.buf, final_chunk).or_else(|| self.soft_cut(&self.buf));
            let Some(pos) = pos else { break; };
            let piece = self.buf[..pos].trim().to_owned();
            self.buf = self.buf[pos..].trim_start_matches(|c| c == ' ' || c == '\t').to_owned();
            if piece.is_empty() { continue; }
            let combined = if self.carry.is_empty() { piece } else { format!("{} {}", self.carry, piece) };
            self.carry.clear();
            let count = combined.chars().count();
            if count < if self.first { MIN_FIRST } else { MIN_CHARS } && !final_chunk {
                self.carry = combined; continue;
            }
            out.push(combined); self.first = false;
        }
        out
    }
}
pub fn split_sentences(input: &str) -> Vec<String> {
    let mut splitter = StreamSplitter::new();
    let cleaned = strip_think(input);
    let mut out = splitter.push(&cleaned); out.extend(splitter.flush()); out
}
pub fn strip_think(input: &str) -> String {
    use regex::Regex;
    use std::sync::OnceLock;
    static COMPLETE:OnceLock<Regex>=OnceLock::new();
    let complete=COMPLETE.get_or_init(||Regex::new(r"(?s)<think>.*?</think>").expect("static think regex"));
    let without_complete=complete.replace_all(input,"");
    let mut value=without_complete.split("<think>").next().unwrap_or("").to_owned();
    for suffix in ["<think","<thin","<thi","<th","<t","<"] {
        if value.ends_with(suffix) {value.truncate(value.len()-suffix.len());break;}
    }
    crate::clean::scrub_lines(&crate::clean::strip_blocks(&value))
}onst TERMS: &str = "\u{3002}\u{ff01}\u{ff1f}.!?؟؛;…";
const CLOSERS: &str = "\"'»”’)]}";
const SOFT: &str = "،,;:";
const MIN_CHARS: usize = 14;
const MIN_FIRST: usize = 6;
const MAX_CHARS: usize = 200;
const SOFT_FIRST: usize = 90;
const ABBREVIATIONS: &[&str] = &["mr","mrs","ms","dr","prof","sr","jr","vs","etc","st","no","fig","inc","ltd","co","approx","e.g","i.e","u.s","a.m","p.m"];

pub struct StreamSplitter { buf: String, carry: String, first: bool }
impl Default for StreamSplitter { fn default() -> Self { Self::new() } }
impl StreamSplitter {
    pub fn new() -> Self { Self { buf: String::new(), carry: String::new(), first: true } }
    pub fn push(&mut self, delta: &str) -> Vec<String> { self.buf.push_str(delta); self.drain(false) }
    pub fn flush(&mut self) -> Vec<String> {
        let mut out = self.drain(true);
        let rest = format!("{} {}", self.carry, self.buf).trim().to_owned();
        self.buf.clear(); self.carry.clear();
        if !rest.is_empty() { out.push(rest); self.first = false; }
        out
    }
    fn is_abbrev(text: &str, dot_byte: usize) -> bool {
        let prefix = &text[..dot_byte];
        let mut start = prefix.len();
        for (i, ch) in prefix.char_indices().rev() {
            if ch.is_ascii_alphabetic() || ch == '.' { start = i; } else { break; }
        }
        let token=prefix[start..].to_ascii_lowercase();\n        ABBREVIATIONS.contains(&token.as_str())
    }
    fn boundary(&self, text: &str, final_chunk: bool) -> Option<usize> {
        let chars: Vec<(usize,char)> = text.char_indices().collect();
        let mut i = 0;
        while i < chars.len() {
            let (byte,ch) = chars[i];
            if ch == '\n' { return Some(byte + 1); }
            if TERMS.contains(ch) {
                let mut j = i + 1;
                while j < chars.len() && (TERMS.contains(chars[j].1) || CLOSERS.contains(chars[j].1)) { j += 1; }
                if j >= chars.len() { return if final_chunk { Some(text.len()) } else { None }; }
                let next = chars[j].1;
                if next.is_whitespace() {
                    if ch == '.' && j == i + 1 && Self::is_abbrev(text, byte) { i = j; continue; }
                    return Some(chars[j].0);
                }
                i = j; continue;
            }
            i += 1;
        }
        None
    }
    fn soft_cut(&self, text: &str) -> Option<usize> {
        let total = self.carry.chars().count() + text.chars().count();
        if self.first && total >= SOFT_FIRST {
            let prefix: String = text.chars().take(140).collect();
            if let Some((i,ch)) = prefix.char_indices().filter(|(_,c)| *c == '،' || *c == ',').last() {
                let cut = i + ch.len_utf8();
                if prefix[..cut].chars().count() >= 26 { return Some(cut); }
            }
        }
        if total > MAX_CHARS {
            let budget = MAX_CHARS.saturating_sub(self.carry.chars().count()).max(MIN_CHARS);
            let window: String = text.chars().take(budget).collect();
            let mut cut = window.char_indices().filter(|(_,c)| SOFT.contains(*c)).map(|(i,c)| i+c.len_utf8()).last();
            if cut.map(|v| window[..v].chars().count() < MIN_CHARS/2).unwrap_or(true) {
                cut = window.rfind(' ').map(|i| i+1);
            }
            return Some(cut.filter(|v| *v > 0).unwrap_or(window.len()));
        }
        None
    }
    fn drain(&mut self, final_chunk: bool) -> Vec<String> {
        let mut out = Vec::new();
        while !self.buf.is_empty() {
            let pos = self.boundary(&self.buf, final_chunk).or_else(|| self.soft_cut(&self.buf));
            let Some(pos) = pos else { break; };
            let piece = self.buf[..pos].trim().to_owned();
            self.buf = self.buf[pos..].trim_start_matches(|c| c == ' ' || c == '\t').to_owned();
            if piece.is_empty() { continue; }
            let combined = if self.carry.is_empty() { piece } else { format!("{} {}", self.carry, piece) };
            self.carry.clear();
            let count = combined.chars().count();
            if count < if self.first { MIN_FIRST } else { MIN_CHARS } && !final_chunk {
                self.carry = combined; continue;
            }
            out.push(combined); self.first = false;
        }
        out
    }
}
pub fn split_sentences(input: &str) -> Vec<String> {
    let mut splitter = StreamSplitter::new();
    let cleaned = strip_think(input);
    let mut out = splitter.push(&cleaned); out.extend(splitter.flush()); out
}
pub fn strip_think(input: &str) -> String {
    let mut value = input.to_owned();
    for tag in ["think", "thinking", "analysis", "reasoning"] {
        let open = format!("<{tag}");
        let close = format!("</{tag}>");
        if let Some(start) = value.to_ascii_lowercase().find(&open) {
            if let Some(end) = value.to_ascii_lowercase()[start..].find(&close) {
                value.replace_range(start..start+end+close.len(), "");
            } else { value.truncate(start); }
        }
    }
    if let Some(start) = value.rfind('<') {
        if value[start..].len() <= 7 && !value[start..].contains('>') { value.truncate(start); }
    }
    value
}

#[cfg(test)]
mod leak_split_tests {
    use super::*;
    #[test]
    fn strips_partial_streamed_think_prefixes() {
        for suffix in ["<", "<t", "<th", "<thi", "<thin", "<think"] {
            assert_eq!(strip_think(&format!("پاسخ {suffix}")),"پاسخ ");
        }
        assert_eq!(strip_think("قبل <think>مخفی</think> بعد"),"قبل  بعد");
    }
}
