use regex::Regex;
use std::sync::OnceLock;

fn tag_open_rx()->Option<&'static Regex> {
 static RX:OnceLock<Option<Regex>>=OnceLock::new();
 RX.get_or_init(||Regex::new(r"(?i)<(?:thinking|think|thoughts|thought|reasoning|reflection|analysis|scratchpad|inner[_ -]?monologue|internal[_ -]?notes?|internal|router|notes?_to_self|reason)(?:\s[^>]*)?>").ok()).as_ref()
}
fn tag_close_rx()->Option<&'static Regex> {
 static RX:OnceLock<Option<Regex>>=OnceLock::new();
 RX.get_or_init(||Regex::new(r"(?i)</(?:thinking|think|thoughts|thought|reasoning|reflection|analysis|scratchpad|inner[_ -]?monologue|internal[_ -]?notes?|internal|router|notes?_to_self|reason)\s*>").ok()).as_ref()
}
pub fn clean_for_speech(input:&str)->String {
 static URL:OnceLock<Option<Regex>>=OnceLock::new();
 static TAG:OnceLock<Option<Regex>>=OnceLock::new();
 static SPACE:OnceLock<Option<Regex>>=OnceLock::new();
 let mut text=scrub_lines(&strip_blocks(input));
 if let Some(rx)=TAG.get_or_init(||Regex::new(r"(?i)\[(neutral|happy|excited|sad|bored|angry|shy|surprised|thinking)\]").ok()).as_ref(){text=rx.replace_all(&text,"").into_owned();}
 if let Some(rx)=URL.get_or_init(||Regex::new(r"https?://\S+").ok()).as_ref(){text=rx.replace_all(&text,"").into_owned();}
 text.retain(|c|!matches!(c as u32,0x1f000..=0x1faff|0x2600..=0x27bf|0xfe0f|0x200d));
 text.retain(|c|!"*_\x60#>~|".contains(c));
 SPACE.get_or_init(||Regex::new(r"\s+").ok()).as_ref()
  .map(|rx|rx.replace_all(&text," ").trim().to_owned()).unwrap_or_else(||text.trim().to_owned())
}
pub fn strip_blocks(input:&str)->String {
 let mut text=input.to_owned();
 // Match LeakGuard's Harmony analysis/commentary filter before ordinary tags.
 static HARM:OnceLock<Option<Regex>>=OnceLock::new();
 if let Some(rx)=HARM.get_or_init(||Regex::new(r"(?is)<\|channel\|>\s*(?:analysis|commentary)\s*<\|message\|>.*?(?:<\|(?:end|start|return|call)\|>|$)").ok()).as_ref(){
  text=rx.replace_all(&text,"").into_owned();
 }
 if let (Some(open_rx),Some(close_rx))=(tag_open_rx(),tag_close_rx()){
  loop {
   let (open_start,open_end)=match open_rx.find(&text){Some(m)=>(m.start(),m.end()),None=>break};
   let close_end=close_rx.find(&text[open_end..]).map(|m|m.end());
   if let Some(close_end)=close_end{text.replace_range(open_start..open_end+close_end,"");}
   else{text.truncate(open_start);break;}
  }
 }
 static SPECIAL:OnceLock<Option<Regex>>=OnceLock::new();
 if let Some(rx)=SPECIAL.get_or_init(||Regex::new(r"(?i)<\|[a-z_]{2,20}\|>(?:\s*(?:assistant|final)\s*<\|message\|>)?").ok()).as_ref(){
  rx.replace_all(&text,"").into_owned()
 }else{text}
}
pub fn scrub_lines(input:&str)->String {
 static RX:OnceLock<Option<Regex>>=OnceLock::new();
 RX.get_or_init(||Regex::new(r"(?im)^[ \t]*(?:\[(?:system(?:\s+note)?|router|route|internal|kira\s+internal|debug|tool\s+note|note\s+to\s+self)[^\]\n]*\]|\((?:internal|router|note\s+to\s+self|system\s+note)[^)\n]*\))[^\n]*\n?").ok()).as_ref()
  .map(|rx|rx.replace_all(input,"").into_owned()).unwrap_or_else(||input.to_owned())
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test]
 fn strips_thinking_without_matching_prefix_words() {
  assert_eq!(strip_blocks("سلام <thinking>private</thinking> دنیا"),"سلام  دنیا");
  assert_eq!(strip_blocks("این واژهٔ thinker باید بماند"),"این واژهٔ thinker باید بماند");
  assert_eq!(strip_blocks("الف <inner-monologue>x</inner-monologue> ب"),"الف  ب");
 }
 #[test]
 fn preserves_final_harmony_channel_and_removes_analysis_channel() {
  let final_text="<|channel|>final<|message|>پاسخ نهایی";
  assert_eq!(strip_blocks(final_text),"پاسخ نهایی");
  let analysis="<|channel|>analysis<|message|>private<|end|>جواب";
  assert_eq!(strip_blocks(analysis),"جواب");
 }
}
