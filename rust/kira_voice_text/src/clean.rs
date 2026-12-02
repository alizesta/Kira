use regex::Regex;
use std::sync::OnceLock;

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
 // Longer tag names precede their prefixes (think/thinking, thought/thoughts,
 // internal/internal_notes) so an unclosed-prefix match cannot eat valid text.
 const TAGS:&[&str]=&["thinking","think","thoughts","thought","reasoning","reflection","analysis","scratchpad","inner_monologue","internal_notes","internal","router","notes_to_self","reason"];
 for tag in TAGS {
  let open=format!("<{tag}");let close=format!("</{tag}>");
  loop {
   let lower=text.to_ascii_lowercase();
   let mut search=0usize;
   let start=loop {
    let Some(relative)=lower[search..].find(&open) else{break None;};
    let candidate=search+relative;
    let boundary=candidate+open.len();
    if lower.as_bytes().get(boundary).map(|b|*b==b'>'||b.is_ascii_whitespace()).unwrap_or(false){break Some(candidate);}
    search=boundary;
   };
   let Some(start)=start else{break;};
   if let Some(end)=lower[start..].find(&close){text.replace_range(start..start+end+close.len(),"");}
   else{text.truncate(start);break;}
  }
 }
 // Harmony analysis/commentary is hidden; final/tool channels must remain intact.
 let mut search_from=0usize;
 loop {
  let lower=text.to_ascii_lowercase();
  if search_from>=lower.len(){break;}
  let Some(relative)=lower[search_from..].find("<|channel|>") else{break;};
  let start=search_from+relative;
  let channel_start=start+"<|channel|>".len();
  let rest=lower[channel_start..].trim_start();
  let channel_len=if rest.starts_with("analysis")&&rest["analysis".len()..].trim_start().starts_with("<|message|>"){Some("analysis".len())}
   else if rest.starts_with("commentary")&&rest["commentary".len()..].trim_start().starts_with("<|message|>"){Some("commentary".len())}
   else{None};
  let Some(channel_len)=channel_len else{search_from=channel_start;continue;};
  let message_rel=match lower[channel_start..].find("<|message|>"){Some(value)=>value,None=>{search_from=channel_start+channel_len;continue;}};
  let message_start=channel_start+message_rel+"<|message|>".len();
  let closes=["<|end|>","<|start|>","<|return|>","<|call|>"];
  let end=closes.iter().filter_map(|marker|lower[message_start..].find(marker).map(|idx|message_start+idx+marker.len())).min();
  if let Some(end)=end{text.replace_range(start..end,"");search_from=start;}else{text.truncate(start);break;}
 }
 static SPECIAL:OnceLock<Regex>=OnceLock::new();
 SPECIAL.get_or_init(||Regex::new(r"(?i)<\|[a-z_]{2,20}\|>(?:\s*(?:assistant|final)\s*<\|message\|>)?").expect("static regex"))
  .replace_all(&text,"").into_owned()
}

pub fn scrub_lines(input:&str)->String {
 input.lines().filter(|line|{
  let lower=line.trim().to_lowercase();
  !["[system note","[router","[route","[internal","[kira internal","[debug","[tool note","[note to self","(internal","(router"]
   .iter().any(|prefix|lower.starts_with(prefix))
 }).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
 use super::*;
 #[test]
 fn strips_thinking_without_matching_think_prefix() {
  assert_eq!(strip_blocks("سلام <thinking>private</thinking> دنیا"),"سلام  دنیا");
  assert_eq!(strip_blocks("این واژهٔ thinker باید بماند"),"این واژهٔ thinker باید بماند");
 }
 #[test]
 fn preserves_final_harmony_channel_and_removes_analysis_channel() {
  let final_text="<|channel|>final<|message|>پاسخ نهایی";
  assert_eq!(strip_blocks(final_text),"پاسخ نهایی");
  let analysis="<|channel|>analysis<|message|>private<|end|>جواب";
  assert_eq!(strip_blocks(analysis),"جواب");
 }
}
