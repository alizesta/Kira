use regex::Regex;
use std::sync::OnceLock;

const ONES: [&str;10] = ["صفر","یک","دو","سه","چهار","پنج","شش","هفت","هشت","نه"];
const TEENS: [&str;10] = ["ده","یازده","دوازده","سیزده","چهارده","پانزده","شانزده","هفده","هجده","نوزده"];
const TENS: [&str;9] = ["بیست","سی","چهل","پنجاه","شصت","هفتاد","هشتاد","نود",""];
const HUNDREDS: [&str;9] = ["صد","دویست","سیصد","چهارصد","پانصد","ششصد","هفتصد","هشتصد","نهصد"];
const JALALI: [&str;12] = ["فروردین","اردیبهشت","خرداد","تیر","مرداد","شهریور","مهر","آبان","آذر","دی","بهمن","اسفند"];
const GREGORIAN: [&str;12] = ["ژانویه","فوریه","مارس","آوریل","مه","ژوئن","ژوئیه","اوت","سپتامبر","اکتبر","نوامبر","دسامبر"];
const ORDINALS: [&str;31] = ["اول","دوم","سوم","چهارم","پنجم","ششم","هفتم","هشتم","نهم","دهم","یازدهم","دوازدهم","سیزدهم","چهاردهم","پانزدهم","شانزدهم","هفدهم","هجدهم","نوزدهم","بیستم","بیست و یکم","بیست و دوم","بیست و سوم","بیست و چهارم","بیست و پنجم","بیست و ششم","بیست و هفتم","بیست و هشتم","بیست و نهم","سی‌ام","سی و یکم"];

pub fn persian_number_words(number: i64) -> String {
    if number < 0 { return format!("منفی {}", persian_number_words(number.saturating_abs())); }
    let n = number as u64;
    if n < 10 { return ONES[n as usize].to_owned(); }
    if n < 20 { return TEENS[(n-10) as usize].to_owned(); }
    if n < 100 {
        let base = TENS[(n/10-2) as usize];
        return if n%10 == 0 { base.to_owned() } else { format!("{base} و {}", persian_number_words((n%10) as i64)) };
    }
    if n < 1000 {
        let base = HUNDREDS[(n/100-1) as usize];
        return if n%100 == 0 { base.to_owned() } else { format!("{base} و {}", persian_number_words((n%100) as i64)) };
    }
    for (scale,label) in [(1_000_000_000_u64,"میلیارد"),(1_000_000,"میلیون"),(1_000,"هزار")] {
        if n >= scale {
            let q=n/scale; let r=n%scale;
            let head = if q==1 && scale==1000 { label.to_owned() } else { format!("{} {label}",persian_number_words(q as i64)) };
            return if r==0 { head } else { format!("{head} و {}",persian_number_words(r as i64)) };
        }
    }
    number.to_string()
}

fn ascii_digits(input: &str) -> String {
    input.chars().map(|c| match c {
        '۰'..='۹' => char::from(b'0'+(c as u32-'۰' as u32) as u8),
        '٠'..='٩' => char::from(b'0'+(c as u32-'٠' as u32) as u8),
        _ => c
    }).collect()
}
fn parse_date(y:u32,m:u32,d:u32) -> Option<String> {
    let (month,year_ok,day_ok) = if (1300..=1499).contains(&y) {
        (JALALI.get(m.checked_sub(1)? as usize)?, true, d>=1 && d<=if m<=6 {31}else{30})
    } else if (1600..=9999).contains(&y) {
        let leap = y%4==0 && (y%100!=0 || y%400==0);
        let max = match m {1|3|5|7|8|10|12=>31,4|6|9|11=>30,2=>if leap{29}else{28},_=>0};
        (GREGORIAN.get(m.checked_sub(1)? as usize)?, true, d>=1 && d<=max)
    } else { ("",false,false) };
    if !year_ok || !day_ok { return None; }
    Some(format!("{} {} {}", ORDINALS.get(d.checked_sub(1)? as usize)?,month,persian_number_words(y as i64)))
}

pub fn expand_persian_numbers(input: &str) -> String {
    static DATE: OnceLock<Regex> = OnceLock::new();
    static TIME: OnceLock<Regex> = OnceLock::new();
    static NUM: OnceLock<Regex> = OnceLock::new();
    if !input.chars().any(|c| ('آ'..='ی').contains(&c)) { return input.to_owned(); }
    let mut value=ascii_digits(input);
    DATE.get_or_init(||Regex::new(r"(?<!\d)(\d{4})[/-](\d{1,2})[/-](\d{1,2})(?!\d)|(?<!\d)(\d{1,2})[/-](\d{1,2})[/-](\d{4})(?!\d)").expect("static date regex"));
    // Date conversion is performed with a boundary-aware scan to avoid changing identifiers.
    let date_rx=DATE.get().expect("initialized");
    value=date_rx.replace_all(&value, |caps: &regex::Captures<'_>| {
        let (y,m,d)=if caps.get(1).is_some(){(caps[1].parse().unwrap_or(0),caps[2].parse().unwrap_or(0),caps[3].parse().unwrap_or(0))}
            else {(caps[3].parse().unwrap_or(0),caps[2].parse().unwrap_or(0),caps[1].parse().unwrap_or(0))};
        parse_date(y,m,d).unwrap_or_else(||caps[0].to_owned())
    }).into_owned();
    let time=TIME.get_or_init(||Regex::new(r"(?<!\d)(\d{1,2}):([0-5]\d)(?!\d)").expect("static time regex"));
    value=time.replace_all(&value,|c:&regex::Captures<'_>|format!("{} و {} دقیقه",persian_number_words(c[1].parse().unwrap_or(0)),persian_number_words(c[2].parse().unwrap_or(0)))).into_owned();
    let num=NUM.get_or_init(||Regex::new(r"(?<![\w./-])\d{1,3}(?:,\d{3})*(?:\.\d+)?(?![\w./-])|(?<![\w./-])\d{4,}(?![\w./-])").expect("static number regex"));
    num.replace_all(&value,|c:&regex::Captures<'_>| {
        let token=&c[0];
        let before=&value[..c.get(0).expect("capture").start()];
        if before.chars().rev().take_while(|ch|ch.is_ascii_alphanumeric()||"_.+-".contains(*ch)).any(|ch|ch.is_ascii_alphabetic()) { return token.to_owned(); }
        let clean=token.replace(',',"");
        if let Some((whole,fraction))=clean.split_once('.') {
            let left=whole.parse::<i64>().ok().map(persian_number_words).unwrap_or_else(||whole.to_owned());
            let right=fraction.chars().filter_map(|d|d.to_digit(10)).map(|d|persian_number_words(d as i64)).collect::<Vec<_>>().join(" ");
            format!("{left} ممیز {right}")
        } else {
            clean.parse::<i64>().ok().filter(|n|*n<=999_999_999_999).map(persian_number_words).unwrap_or_else(||token.to_owned())
        }
    }).into_owned()
}
