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
 const TAGS:&[&str]=&["think","thinking","thought","thoughts","reasoning","reflection","analysis","scratchpad","inner_monologue","internal","internal_notes","router","notes_to_self","reason"];
 for tag in TAGS {
  let open=format!("<{tag}");let close=format!("</{tag}>");
  loop {
   let lower=text.to_lowercase();
   let Some(start)=lower.find(&open) else{break;};
   if let Some(end)=lower[start..].find(&close){text.replace_range(start..start+end+close.len(),"");}
   else{text.truncate(start);break;}
  }
 }
 for close in ["<|end|>","<|start|>","<|return|>","<|call|>"] {
  let lower=text.to_lowercase();
  if let Some(start)=lower.find("<|channel|>") {
   if let Some(end)=lower[start..].find(close){text.replace_range(start..start+end+close.len(),"");}
   else{text.truncate(start);}
  }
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
