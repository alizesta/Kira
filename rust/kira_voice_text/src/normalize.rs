use regex::Regex;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

fn re(pattern:&str)->Regex { Regex::new(pattern).expect("static regex") }
const TECH_TERMS:&[(&str,&str)]=&[
 ("chatgpt","چت‌جی‌پی‌تی"),("kira","کیرا"),("gemini","جِمِنای"),("ollama","اُلاما"),
 ("elevenlabs","اِلِوِن‌لَبز"),("openai","اوپن‌ای‌آی"),("deepseek","دیپ‌سیک"),
 ("vulkan","وولکان"),("openrouter","اوپن‌روتر"),("cloudflare","کلادفلر"),("mistral","میسترال"),
 ("grok","گراک"),("claude","کلود"),("codex","کُدِکس"),("opencode","اوپن‌کُد"),
 ("ffmpeg","اِف‌اِف‌اِم‌پِگ"),("onnx","اُن‌اِن‌اِکس"),("wav","وَو"),("mp3","اِم‌پی‌تری"),
 ("fps","اِف‌پی‌اِس"),("piper","پایپر"),("python","پایتون"),("windows","ویندوز"),("linux","لینوکس"),
 ("wi-fi","وای‌فای"),("gpu","جی‌پی‌یو"),("cpu","سی‌پی‌یو"),("ram","رَم"),("vram","وی‌رَم"),
 ("api","اِی‌پی‌آی"),("asr","اِی‌اِس‌آر"),("stt","اِس‌تی‌تی"),("tts","تی‌تی‌اِس"),
 ("llm","اِل‌اِل‌اِم"),("json","جِی‌سان"),("gui","جی‌یو‌آی"),("ui","یو‌آی"),
 ("usb","یو‌اِس‌بی"),("ssd","اِس‌اِس‌دی"),("amd","اِی‌اِم‌دی")
];
fn technical_term_patterns()->&'static Vec<(Regex,&'static str)> {
 static PATTERNS:OnceLock<Vec<(Regex,&'static str)>>=OnceLock::new();
 PATTERNS.get_or_init(||TECH_TERMS.iter().map(|(term,spoken)|{
  (re(&format!(r"(?i){}",Regex::escape(term))),*spoken)
 }).collect())
}
fn replace_chars(input:&str,tts:bool)->String {
 let mut out=String::with_capacity(input.len());
 for ch in input.chars() {
  let mapped=match ch {
   'ي'|'ى'=>Some('ی'),'ك'=>Some('ک'),'ة' if !tts=>Some('ه'),
   '\u{0640}'|'\u{200b}'|'\u{200d}'|'\u{200e}'|'\u{200f}'|
   '\u{202a}'|'\u{202b}'|'\u{202c}'|'\u{202d}'|'\u{202e}'|
   '\u{2066}'|'\u{2067}'|'\u{2068}'|'\u{2069}'=>None,_=>Some(ch)
  };
  if let Some(c)=mapped{out.push(c);}
 }out
}
pub fn normalize_fa(input:&str)->String {
 static WS:OnceLock<Regex>=OnceLock::new();
 let mut value=replace_chars(input,false);
 value.retain(|c|!matches!(c as u32,0x064b..=0x065f|0x0670));
 let chars:Vec<char>=value.chars().collect();let mut joined=String::with_capacity(value.len());let mut i=0;
 while i<chars.len() {
  let at_word_start=i==0||(!chars[i-1].is_alphanumeric()&&chars[i-1]!='_'&&chars[i-1]!='\u{200c}');
  let prefix_len=if i+2<chars.len()&&chars[i]=='ن'&&chars[i+1]=='م'&&chars[i+2]=='ی'{3}
   else if i+1<chars.len()&&chars[i]=='م'&&chars[i+1]=='ی'{2}else{0};
  if at_word_start&&prefix_len>0&&i+prefix_len<chars.len()
   &&(chars[i+prefix_len].is_whitespace()||chars[i+prefix_len]=='\u{00a0}')
   &&i+prefix_len+1<chars.len()&&('\u{0600}'..='\u{06ff}').contains(&chars[i+prefix_len+1]) {
   for c in &chars[i..i+prefix_len]{joined.push(*c);}joined.push('\u{200c}');i+=prefix_len;
   while i<chars.len()&&(chars[i].is_whitespace()||chars[i]=='\u{00a0}') {i+=1;}continue;
  }
  joined.push(chars[i]);i+=1;
 }
 let mut out=String::new();let mut it=joined.chars().peekable();
 while let Some(c)=it.next(){out.push(c);if ".!؟?،,".contains(c){let mut repeats=0;while it.peek()==Some(&c){it.next();repeats+=1;}if repeats<2{for _ in 0..repeats{out.push(c);}}}}
 WS.get_or_init(||re(r"\s+")).replace_all(&out," ").trim().to_owned()
}
pub fn normalize_persian_tts_text(input:&str)->String {
 static SPACE:OnceLock<Regex>=OnceLock::new();
 static ZWNJ:OnceLock<Regex>=OnceLock::new();
 static MI_PREFIX:OnceLock<Regex>=OnceLock::new();
 static SUFFIX:OnceLock<Regex>=OnceLock::new();
 static NON_NUMERIC_COMMA:OnceLock<Regex>=OnceLock::new();
 static PUNCT_SPACE:OnceLock<Regex>=OnceLock::new();
 static DOUBLE_SPACE:OnceLock<Regex>=OnceLock::new();
 let mut value:String=replace_chars(input,true).nfc().collect();
 value=value.replace("\r\n","\n").replace('\r',"\n");
 value=SPACE.get_or_init(||re(r"[ \t\u{00a0}\u{2009}]+")).replace_all(&value," ").into_owned();
 value=ZWNJ.get_or_init(||re(r"\s*\u{200c}\s*")).replace_all(&value,"\u{200c}").into_owned();
 value=MI_PREFIX.get_or_init(||re(r"(^|\s)(ن?می)\s+([آ-ی])")).replace_all(&value,"$1$2\u{200c}$3").into_owned();
 value=SUFFIX.get_or_init(||re(r"([آ-ی])\s+(ها|های|هایی|تر|ترین)([،؛؟.!,:; ]|$)")).replace_all(&value,"$1\u{200c}$2$3").into_owned();
 if value.chars().any(|c|('\u{0600}'..='\u{06ff}').contains(&c)) {
  for (pattern,spoken) in technical_term_patterns() {
   let mut rebuilt=String::with_capacity(value.len());let mut last=0;
   for m in pattern.find_iter(&value) {
    let before=value[..m.start()].chars().last();let after=value[m.end()..].chars().next();
    if before.map(|c|c.is_ascii_alphanumeric()).unwrap_or(false)||after.map(|c|c.is_ascii_alphanumeric()).unwrap_or(false){continue;}
    rebuilt.push_str(&value[last..m.start()]);rebuilt.push_str(spoken);last=m.end();
   }
   if last>0{rebuilt.push_str(&value[last..]);value=rebuilt;}
  }
  value=NON_NUMERIC_COMMA.get_or_init(||re(r",")).replace_all(&value,|m:&regex::Captures<'_>|m[0].to_owned()).into_owned();
  let chars:Vec<char>=value.chars().collect();let mut converted=String::with_capacity(value.len());
  for (i,c) in chars.iter().enumerate(){if *c==','&&!(i>0&&i+1<chars.len()&&chars[i-1].is_ascii_digit()&&chars[i+1].is_ascii_digit()){converted.push('،');}else{converted.push(*c);}}
  value=converted.replace(';',"؛").replace('?',"؟");
 }
 value=PUNCT_SPACE.get_or_init(||re(r"\s+([،؛؟!,:;])")).replace_all(&value,"$1").into_owned();
 value=PUNCT_SPACE.get_or_init(||re(r"([،؛؟!])([^\s])")).replace_all(&value,"$1 $2").into_owned();
 DOUBLE_SPACE.get_or_init(||re(r" {2,}")).replace_all(&value," ").trim().to_owned()
}
