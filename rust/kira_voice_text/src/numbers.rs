use regex::Regex;
use std::sync::OnceLock;
const ONES:[&str;10]=["صفر","یک","دو","سه","چهار","پنج","شش","هفت","هشت","نه"];
const TEENS:[&str;10]=["ده","یازده","دوازده","سیزده","چهارده","پانزده","شانزده","هفده","هجده","نوزده"];
const TENS:[&str;8]=["بیست","سی","چهل","پنجاه","شصت","هفتاد","هشتاد","نود"];
const HUNDREDS:[&str;9]=["صد","دویست","سیصد","چهارصد","پانصد","ششصد","هفتصد","هشتصد","نهصد"];
const JALALI:[&str;12]=["فروردین","اردیبهشت","خرداد","تیر","مرداد","شهریور","مهر","آبان","آذر","دی","بهمن","اسفند"];
const GREGORIAN:[&str;12]=["ژانویه","فوریه","مارس","آوریل","مه","ژوئن","ژوئیه","اوت","سپتامبر","اکتبر","نوامبر","دسامبر"];
const ORDINALS:[&str;31]=["اول","دوم","سوم","چهارم","پنجم","ششم","هفتم","هشتم","نهم","دهم","یازدهم","دوازدهم","سیزدهم","چهاردهم","پانزدهم","شانزدهم","هفدهم","هجدهم","نوزدهم","بیستم","بیست و یکم","بیست و دوم","بیست و سوم","بیست و چهارم","بیست و پنجم","بیست و ششم","بیست و هفتم","بیست و هشتم","بیست و نهم","سی‌ام","سی و یکم"];
pub fn persian_number_words(n:i64)->String {
 if n<0{return format!("منفی {}",persian_number_words(n.saturating_abs()));}let v=n as u64;
 if v<10{return ONES[v as usize].into();}if v<20{return TEENS[(v-10) as usize].into();}
 if v<100{let base=TENS[(v/10-2) as usize];return if v%10==0{base.into()}else{format!("{base} و {}",persian_number_words((v%10) as i64))};}
 if v<1000{let base=HUNDREDS[(v/100-1) as usize];return if v%100==0{base.into()}else{format!("{base} و {}",persian_number_words((v%100) as i64))};}
 for (scale,label) in [(1_000_000_000u64,"میلیارد"),(1_000_000,"میلیون"),(1_000,"هزار")]{if v>=scale{let q=v/scale;let r=v%scale;let head:String=if q==1&&scale==1000{label.to_owned()}else{format!("{} {label}",persian_number_words(q as i64))};return if r==0{head}else{format!("{head} و {}",persian_number_words(r as i64))};}}
 n.to_string()
}
fn digits(s:&str)->String{s.chars().map(|c|match c{'۰'..='۹'=>char::from(b'0'+(c as u32-'۰' as u32) as u8),'٠'..='٩'=>char::from(b'0'+(c as u32-'٠' as u32) as u8),_=>c}).collect()}
fn valid_date(y:u32,m:u32,d:u32)->Option<String>{
 let (months,max)=if (1300..=1499).contains(&y){(JALALI,if m<=6{31}else{30})}else if (1600..=9999).contains(&y){let leap=y%4==0&&(y%100!=0||y%400==0);let max=match m{1|3|5|7|8|10|12=>31,4|6|9|11=>30,2=>if leap{29}else{28},_=>0};(GREGORIAN,max)}else{return None;};
 if m==0||m>12||d==0||d>max{return None;}Some(format!("{} {} {}",ORDINALS[(d-1) as usize],months[(m-1) as usize],persian_number_words(y as i64)))
}
fn boundary_ok(s:&str,start:usize,end:usize)->bool{
 let before=s[..start].chars().last();let after=s[end..].chars().next();
 !before.map(|c|c.is_ascii_digit()).unwrap_or(false)&&!after.map(|c|c.is_ascii_digit()).unwrap_or(false)
}
fn replace_captures<F>(s:&str,rx:&Regex,mut f:F)->String where F:FnMut(&regex::Captures<'_>,&str)->String{
 let mut out=String::with_capacity(s.len());let mut last=0;
 for caps in rx.captures_iter(s){let m=caps.get(0).expect("whole match");if m.start()<last{continue;}out.push_str(&s[last..m.start()]);out.push_str(&f(&caps,s));last=m.end();}
 out.push_str(&s[last..]);out
}
pub fn expand_persian_numbers(input:&str)->String{
 static DATE:OnceLock<Regex>=OnceLock::new();static TIME:OnceLock<Regex>=OnceLock::new();static NUM:OnceLock<Regex>=OnceLock::new();
 if !input.chars().any(|c|('آ'..='ی').contains(&c)){return input.into();}
 let mut value=digits(input);
 let date=DATE.get_or_init(||Regex::new(r"(\d{4})[/-](\d{1,2})[/-](\d{1,2})|(\d{1,2})[/-](\d{1,2})[/-](\d{4})").expect("static date regex"));
 value=replace_captures(&value,date,|c,s|{let m=c.get(0).unwrap();if !boundary_ok(s,m.start(),m.end()){return m.as_str().into();}let(y,mo,d)=if c.get(1).is_some(){(c[1].parse().unwrap_or(0),c[2].parse().unwrap_or(0),c[3].parse().unwrap_or(0))}else{(c[6].parse().unwrap_or(0),c[5].parse().unwrap_or(0),c[4].parse().unwrap_or(0))};valid_date(y,mo,d).unwrap_or_else(||m.as_str().into())});
 let time=TIME.get_or_init(||Regex::new(r"(\d{1,2}):([0-5]\d)").expect("static time regex"));
 value=replace_captures(&value,time,|c,s|{let m=c.get(0).unwrap();if !boundary_ok(s,m.start(),m.end()){return m.as_str().into();}format!("{} و {} دقیقه",persian_number_words(c[1].parse().unwrap_or(0)),persian_number_words(c[2].parse().unwrap_or(0)))});
 let num=NUM.get_or_init(||Regex::new(r"(?:\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d{4,}|\d{1,3}(?:\.\d+)?)").expect("static number regex"));
 replace_captures(&value,num,|c,s|{
  let m=c.get(0).unwrap();let token=m.as_str();
  let before=s[..m.start()].chars().last();let after=s[m.end()..].chars().next();
  if before.map(|ch|ch.is_alphanumeric()||"._/-".contains(ch)).unwrap_or(false)||after.map(|ch|ch.is_alphanumeric()||"._/-".contains(ch)).unwrap_or(false){return token.into();}
  let prefix=s[..m.start()].trim_end();
  let technical=prefix.split_whitespace().last().map(|word|{
   let mut chars=word.chars();chars.next().map(|first|first.is_ascii_uppercase()&&word.chars().all(|ch|ch.is_ascii_alphanumeric()||"_.+-".contains(ch))).unwrap_or(false)
  }).unwrap_or(false);
  if technical{return token.into();}
  let clean=token.replace(',',"");
  if let Some((whole,frac))=clean.split_once('.') {let left=whole.parse::<i64>().ok().map(persian_number_words).unwrap_or_else(||whole.into());let right=frac.chars().filter_map(|d|d.to_digit(10)).map(|d|persian_number_words(d as i64)).collect::<Vec<_>>().join(" ");format!("{left} ممیز {right}")}
  else{clean.parse::<i64>().ok().filter(|n|*n<=999_999_999_999).map(persian_number_words).unwrap_or_else(||token.into())}
 })
}
