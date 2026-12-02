use regex::Regex;
use std::sync::OnceLock;

fn tag_open_rx()->&'static Regex {
 static RX:OnceLock<Regex>=OnceLock::new();
 RX.get_or_init(||Regex::new(r"(?i)<(?:thinking|think|thoughts|thought|reasoning|reflection|analysis|scratchpad|inner[_ -]?monologue|internal[_ -]?notes?|internal|router|notes?_to_self|reason)(?:\s[^>]*)?>").expect("static tag-open regex"))
}
fn tag_close_rx()->&'static Regex {
 static RX:OnceLock<Regex>=OnceLock::new();
 RX.get_or_init(||Regex::new(r"(?i)</(?:thinking|think|thoughts|thought|reasoning|reflection|analysis|scratchpad|inner[_ -]?monologue|internal[_ -]?notes?|internal|router|notes?_to_self|reason)\s*>").expect("static tag-close regex"))
}
pub fn clean_for_speech(input:&str)->String {
 static URL:OnceLock<Regex>=OnceLock::new();static TAG:OnceLock<Regex>=OnceLock::new();static SPACE:OnceLock<Regex>=OnceLock::new();
 let mut text=scrub_lines(&strip_blocks(input));
 text=TAG.get_or_init(||Regex::new(r"(?i)\[(neutral|happy|excited|sad|bored|angry|shy|surprised|thinking)\]").expect("static regex")).replace_all(&text,"").into_owned();
 text=URL.get_or_init(||Regex::new(r"https?://\S+").expect("static regex")).replace_all(&text,"").into_owned();
 text.retain(|c|!matches!(c as u32,0x1f000..=0x1faff|0x2600..=0x27bf|0xfe0f|0x200d));
 text.retain(|c|!"*_\x60#>~|".contains(c));
 SPACE.get_or_init(||Regex::new(r"\s+").expect("static regex")).replace_all(&text," ").trim().to_owned()
}
pub fn strip_blocks(input:&str)->String {
 let mut text=input.to_owned();
 loop {
  let Some(open)=tag_open_rx().find(&text) else{break;};
  if let Some(close)=tag_close_rx().find(&text[open.end()..]) {
   text.replace_range(open.start()..open.end()+close.end(),"");
  } else {text.truncate(open.start());break;}
 }
 // Match LeakGuard's non-streaming Harmony filter: only analysis/commentary
 // channels are removed; final and tool channels remain visible.
 loop {
  let lower=text.to_ascii_lowercase();
  let Some(start)=lower.find("<|channel|>") else{break;};
  let channel_start=start+"<|channel|>".len();
  let rest=lower[channel_start..].trim_start();
  let channel_len=if rest.starts_with("analysis")&&rest["analysis".len()..].trim_start().starts_with("<|message|>"){Some("analysis".len())}
   else if rest.starts_with("commentary")&&rest["commentary".len()..].trim_start().starts_with("<|message|>"){Some("commentary".len())}
   else{None};
  let Some(channel_len)=channel_len else{
   let next=channel_start;
   if next>=lower.len(){break;}
   // Skip this non-internal channel and continue searching for a later analysis block.
   let remainder=&lower[next..];
   if let Some(relative)=remainder.find("<|channel|>"){let next_start=next+relative;
    // Keep everything before the later marker while allowing the next iteration to process it.
    if next_start==start {break;}
    let prefix=text[..next_start].to_owned();
    let suffix=text[next_start..].to_owned();
    text=prefix+&suffix;
    // Search only the suffix on the next pass by moving the marker to the front of a temporary scan.
    let later=suffix.find("<|channel|>");
    if later.is_none(){break;}
    let marker=next_start+later.unwrap();
    if marker>0 {
     let before=text[..marker].to_owned();
     let after=text[marker..].to_owned();
     text=before+&after;
    }
    // A non-internal channel is harmless; stop if no analysis marker follows.
    let after_marker=&text[marker+"<|channel|>".len()..].to_ascii_lowercase();
    if !after_marker.trim_start().starts_with("analysis") && !after_marker.trim_start().starts_with("commentary"){break;}
    continue;
   }
   break;
  };
  let message_rel=match lower[channel_start..].find("<|message|>"){Some(value)=>value,None=>{break;}};
  let message_start=channel_start+message_rel+"<|message|>".len();
  let closes=["<|end|>","<|start|>","<|return|>","<|call|>"];
  let end=closes.iter().filter_map(|marker|lower[message_start..].find(marker).map(|idx|message_start+idx+marker.len())).min();
  if let Some(end)=end{text.replace_range(start..end,"");}else{text.truncate(start);break;}
  let _=channel_len;
 }
 static SPECIAL:OnceLock<Regex>=OnceLock::new();
 SPECIAL.get_or_init(||Regex::new(r"(?i)<\|[a-z_]{2,20}\|>(?:\s*(?:assistant|final)\s*<\|message\|>)?").expect("static regex"))
  .replace_all(&text,"").into_owned()
}
pub fn scrub_lines(input:&str)->String {
 static RX:OnceLock<Regex>=OnceLock::new();
 RX.get_or_init(||Regex::new(r"(?im)^[ \t]*(?:\[(?:system(?:\s+note)?|router|route|internal|kira\s+internal|debug|tool\s+note|note\s+to\s+self)[^\]\n]*\]|\((?:internal|router|note\s+to\s+self|system\s+note)[^)\n]*\))[^\n]*\n?").expect("static note-line regex"))
  .replace_all(input,"").into_owned()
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
