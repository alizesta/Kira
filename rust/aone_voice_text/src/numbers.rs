use regex::{Captures,Regex};
use std::sync::OnceLock;
const UNITS:&[&str]=&["","یک","دو","سه","چهار","پنج","شش","هفت","هشت","نه"];
const TEENS:&[&str]=&["ده","یازده","دوازده","سیزده","چهارده","پانزده","شانزده","هفده","هجده","نوزده"];
const TENS:&[&str]=&["بیست","سی","چهل","پنجاه","شصت","هفتاد","هشتاد","نود"];
const HUNDREDS:&[&str]=&["","صد","دویست","سیصد","چهارصد","پانصد","ششصد","هفتصد","هشتصد","نهصد"];
const SCALES:&[(i64,&str)]=&[(1_000_000_000,"میلیارد"),(1_000_000,"میلیون"),(1_000,"هزار")];
const JALALI:&[&str]=&["فروردین","اردیبهشت","خرداد","تیر","مرداد","شهریور","مهر","آبان","آذر","دی","بهمن","اسفند"];
const GREGORIAN:&[&str]=&["ژانویه","فوریه","مارس","آوریل","مه","ژوئن","ژوئیه","اوت","سپتامبر","اکتبر","نوامبر","دسامبر"];
const ORDINALS:&[&str]=&["یکم","دوم","سوم","چهارم","پنجم","ششم","هفتم","هشتم","نهم","دهم","یازدهم","دوازدهم","سیزدهم","چهاردهم","پانزدهم","شانزدهم","هفدهم","هجدهم","نوزدهم","بیستم","بیست و یکم","بیست و دوم","بیست و سوم","بیست و چهارم","بیست و پنجم","بیست و ششم","بیست و هفتم","بیست و هشتم","بیست و نهم","سی‌ام","سی و یکم"];
fn date_rx()->Option<&'static Regex>{static RX:OnceLock<Option<Regex>>=OnceLock::new();RX.get_or_init(||Regex::new(r"(\d{4})[/-](\d{1,2})[/-](\d{1,2})|(\d{1,2})[/-](\d{1,2})[/-](\d{4})").ok()).as_ref()}
fn time_rx()->Option<&'static Regex>{static RX:OnceLock<Option<Regex>>=OnceLock::new();RX.get_or_init(||Regex::new(r"(\d{1,2}):([0-5]\d)").ok()).as_ref()}
fn number_rx()->Option<&'static Regex>{static RX:OnceLock<Option<Regex>>=OnceLock::new();RX.get_or_init(||Regex::new(r"(?:\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d{4,}|\d{1,3}(?:\.\d+)?)").ok()).as_ref()}
fn digits(input:&str)->String{input.chars().map(|c|{let n=c as u32;if (0x06f0..=0x06f9).contains(&n){char::from(b'0'+(n-0x06f0) as u8)}else if (0x0660..=0x0669).contains(&n){char::from(b'0'+(n-0x0660) as u8)}else{c}}).collect()}
fn under_thousand(n:i64)->String{
 if n==0{return String::new();}let mut parts=Vec::new();let h=(n/100) as usize;let r=n%100;
 if h>0{parts.push(HUNDREDS[h]);}
 if (10..20).contains(&r){parts.push(TEENS[(r-10) as usize]);}
 else{let t=(r/10) as usize;if t>1{parts.push(TENS[t-2]);}let u=(r%10) as usize;if u>0{parts.push(UNITS[u]);}else if t==1{parts.push(TEENS[0]);}}
 parts.join(" و ")
}
pub fn persian_number_words(n:i64)->String{
 if n==0{return "صفر".into();}let mut value=n.saturating_abs();let mut parts=Vec::new();
 for (scale,label) in SCALES{if value>=*scale{let q=value/scale;let r=value%scale;let head=if q==1&&*scale==1_000{"هزار".to_owned()}else{format!("{} {}",persian_number_words(q),label)};parts.push(head);value=r;}}
 if value>0{parts.push(under_thousand(value));}parts.join(" و ")
}
fn valid_date(y:u32,m:u32,d:u32)->Option<String>{
 let jalali=(1300..1500).contains(&y);let gregorian=(1600..=9999).contains(&y);if !jalali&&!gregorian{return None;}
 let (months,max)=if jalali{(JALALI,if m<=6{31}else{30})}else{
  let max=match m{1|3|5|7|8|10|12=>31,4|6|9|11=>30,2=>if y%400==0||(y%4==0&&y%100!=0){29}else{28},_=>0};(GREGORIAN,max)
 };
 if m==0||m>12||d==0||d>max{return None;}
 Some(format!("{} {} {}",ORDINALS[(d-1) as usize],months[(m-1) as usize],persian_number_words(y as i64)))
}
fn boundary_ok(s:&str,start:usize,end:usize,word:bool)->bool{
 let before=s[..start].chars().last();let after=s[end..].chars().next();
 let bad=|c:char|if word{c.is_alphanumeric()||"._/-".contains(c)}else{c.is_ascii_digit()};
 !before.map(bad).unwrap_or(false)&&!after.map(bad).unwrap_or(false)
}
fn replace_captures<F>(s:&str,rx:&Regex,mut f:F)->String where F:FnMut(&Captures<'_>,&str)->String{
 let mut out=String::new();let mut last=0;
 for c in rx.captures_iter(s){let Some(m)=c.get(0) else{continue;};out.push_str(&s[last..m.start()]);out.push_str(&f(&c,s));last=m.end();}
 out.push_str(&s[last..]);out
}
pub fn expand_persian_numbers(input:&str)->String{
 let mut value=digits(input);
 if let Some(rx)=date_rx(){value=replace_captures(&value,rx,|c,s|{
  let Some(m)=c.get(0) else{return String::new();};
  if !boundary_ok(s,m.start(),m.end(),false){return m.as_str().into();}
  let (y,mo,d)=if c.get(1).is_some(){(c[1].parse().unwrap_or(0),c[2].parse().unwrap_or(0),c[3].parse().unwrap_or(0))}
   else{(c[6].parse().unwrap_or(0),c[5].parse().unwrap_or(0),c[4].parse().unwrap_or(0))};
  valid_date(y,mo,d).unwrap_or_else(||m.as_str().into())
 });}
 if let Some(rx)=time_rx(){value=replace_captures(&value,rx,|c,s|{
  let Some(m)=c.get(0) else{return String::new();};
  if !boundary_ok(s,m.start(),m.end(),false){return m.as_str().into();}
  format!("{} و {} دقیقه",persian_number_words(c[1].parse().unwrap_or(0)),persian_number_words(c[2].parse().unwrap_or(0)))
 });}
 if let Some(rx)=number_rx(){value=replace_captures(&value,rx,|c,s|{
  let Some(m)=c.get(0) else{return String::new();};
  if !boundary_ok(s,m.start(),m.end(),true){return m.as_str().into();}
  let token=m.as_str();let prefix=&s[..m.start()];
  let technical=prefix.split_whitespace().last().map(|word|{
   let mut chars=word.chars();chars.next().map(|first|first.is_ascii_uppercase()&&word.chars().all(|ch|ch.is_ascii_alphanumeric()||"_.+-".contains(ch))).unwrap_or(false)
  }).unwrap_or(false);
  if technical{return token.into();}
  let clean=token.replace(',',"");
  if let Some((whole,fraction))=clean.split_once('.') {
   if let Ok(n)=whole.parse::<i64>(){format!("{} ممیز {}",persian_number_words(n),fraction.chars().map(|c|persian_number_words(c.to_digit(10).unwrap_or(0) as i64)).collect::<Vec<_>>().join(" "))}
   else{token.into()}
  }else if let Ok(n)=clean.parse::<i64>().ok().filter(|n|*n<=999_999_999_999).ok_or(()) {persian_number_words(n)}else{token.into()}
 });}
 value
}
