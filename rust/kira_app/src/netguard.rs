//! Shared outbound URL validation and privacy policy for Web Search and MCP (KRP-024). Ports the PURE policy half of
//! `kira/webintel/netguard.py`: address cleaning, SSRF host rules and the outbound privacy filters.
//! It never opens a socket: the HTTP/DNS adapter calls `check_static` before connecting, resolves the
//! name itself, then calls `check_resolved` on the DNS answer (and again on the real peer address and on
//! every redirect hop). Nothing here trusts the model or the page.
//!
//! Tightenings over the Python guard (SSRF hardening that needs no DNS): legacy numeric host spellings
//! (`2130706433`, `0x7f.1`, `127.1`, `0177.0.0.1`) are refused outright, hosts may only contain
//! `[a-z0-9._-]` after IDNA, and IPv6 is allowed only inside global unicast `2000::/3` minus the special
//! ranges (so NAT64/6to4/Teredo forms are refused rather than unwrapped). Messages are English and stable
//! codes; the presentation layer localizes them (Python messages were Persian).

use std::net::{IpAddr, Ipv4Addr};

pub const ALLOWED_PORTS: [u16; 4] = [80, 443, 8080, 8443];
const BAD_SUFFIXES: [&str; 9] = [
    ".local", ".localhost", ".internal", ".lan", ".home", ".home.arpa", ".corp", ".intranet", ".localdomain",
];
pub const MAX_URL_CHARS: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuardError {
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GuardError {}

fn err<T>(code: &'static str, message: &str) -> Result<T, GuardError> {
    Err(GuardError {
        code,
        message: message.to_owned(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CleanUrl {
    pub scheme: String,
    /// ASCII (IDNA/punycode) host, lower-case; IPv6 without brackets.
    pub host: String,
    pub port: Option<u16>,
    pub path: String,
    pub query: String,
    /// Normalised text: `scheme://host[:port]path[?query]`, no fragment, no userinfo.
    pub text: String,
}

impl CleanUrl {
    pub fn effective_port(&self) -> u16 {
        self.port.unwrap_or(if self.scheme == "https" { 443 } else { 80 })
    }
}

fn scheme_end(s: &str) -> Option<usize> {
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    for (i, c) in chars {
        if c == ':' {
            return Some(i);
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return None;
        }
    }
    None
}

/// Python `^[^/]+:\d+(/|$)` — `localhost:8080/x` is a host:port, not a scheme.
fn looks_like_host_port(s: &str) -> bool {
    let Some(colon) = s.find(':') else {
        return false;
    };
    if colon == 0 || s[..colon].contains('/') {
        return false;
    }
    let rest = &s[colon + 1..];
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && matches!(rest[digits..].chars().next(), None | Some('/'))
}

// ---- punycode (RFC 3492) -------------------------------------------------

fn adapt(mut delta: u32, points: u32, first: bool) -> u32 {
    delta = if first { delta / 700 } else { delta / 2 };
    delta += delta / points;
    let mut k = 0;
    while delta > 455 {
        delta /= 35;
        k += 36;
    }
    k + 36 * delta / (delta + 38)
}

fn digit(d: u32) -> char {
    if d < 26 {
        (b'a' + d as u8) as char
    } else {
        (b'0' + (d - 26) as u8) as char
    }
}

fn punycode(label: &str) -> Option<String> {
    let input: Vec<u32> = label.chars().map(u32::from).collect();
    let mut out: String = label.chars().filter(char::is_ascii).collect();
    let basic = out.chars().count() as u32;
    let mut handled = basic;
    if basic > 0 {
        out.push('-');
    }
    let (mut n, mut delta, mut bias) = (128u32, 0u32, 72u32);
    while (handled as usize) < input.len() {
        let m = input.iter().copied().filter(|&c| c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(handled + 1)?)?;
        n = m;
        for &c in &input {
            if c < n {
                delta = delta.checked_add(1)?;
            }
            if c == n {
                let mut q = delta;
                let mut k = 36;
                loop {
                    let t = if k <= bias {
                        1
                    } else if k >= bias + 26 {
                        26
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out.push(digit(t + (q - t) % (36 - t)));
                    q = (q - t) / (36 - t);
                    k += 36;
                }
                out.push(digit(q));
                bias = adapt(delta, handled + 1, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Some(out)
}

fn ascii_host(host: &str) -> Result<String, GuardError> {
    let lower = host.to_lowercase();
    let mut labels = Vec::new();
    for label in lower.split('.') {
        let l = if label.is_ascii() {
            label.to_owned()
        } else {
            match punycode(label) {
                Some(p) => format!("xn--{p}"),
                None => return err("bad_host", "Site name is invalid."),
            }
        };
        labels.push(l);
    }
    let joined = labels.join(".");
    let trimmed = joined.trim_end_matches('.');
    if trimmed.is_empty()
        || trimmed.len() > 253
        || labels.iter().any(|l| l.len() > 63)
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'))
    {
        return err("bad_host", "Site name is invalid.");
    }
    Ok(joined)
}

fn split_authority(authority: &str) -> Result<(String, Option<u16>), GuardError> {
    let invalid = || GuardError {
        code: "invalid_url",
        message: "Address is invalid.".into(),
    };
    let (host, port_text) = if let Some(rest) = authority.strip_prefix('[') {
        let end = rest.find(']').ok_or_else(invalid)?;
        let after = &rest[end + 1..];
        let port = match after {
            "" => "",
            p => p.strip_prefix(':').ok_or_else(invalid)?,
        };
        (rest[..end].to_owned(), port)
    } else {
        match authority.rfind(':') {
            Some(i) => (authority[..i].to_owned(), &authority[i + 1..]),
            None => (authority.to_owned(), ""),
        }
    };
    let port = if port_text.is_empty() {
        None
    } else if port_text.chars().all(|c| c.is_ascii_digit()) {
        Some(port_text.parse::<u16>().map_err(|_| invalid())?)
    } else {
        return Err(invalid());
    };
    Ok((host, port))
}

/// Normalise a user/model supplied address: trim, add `https://`, drop `#fragment`, refuse userinfo.
pub fn clean_url(url: &str) -> Result<CleanUrl, GuardError> {
    let mut s = url.trim().trim_matches(['<', '>', '"', '\'']).to_owned();
    if s.is_empty() {
        return err("empty_url", "Address is empty.");
    }
    if s.chars().count() > MAX_URL_CHARS {
        return err("invalid_url", "Address is too long.");
    }
    if s.chars().any(char::is_control) || s.contains(char::is_whitespace) {
        return err("invalid_url", "Address is invalid.");
    }
    let has_scheme = scheme_end(&s).is_some_and(|i| s[i..].starts_with("://"));
    if !has_scheme {
        if scheme_end(&s).is_some() && !looks_like_host_port(&s) {
            return err("scheme", "Only http/https addresses are allowed.");
        }
        s = format!("https://{s}");
    }
    let split = s.find("://").unwrap_or(0);
    let scheme = s[..split].to_lowercase();
    if scheme != "http" && scheme != "https" {
        return err("scheme", "Only http/https addresses are allowed.");
    }
    let rest = &s[split + 3..];
    let rest = rest.split('#').next().unwrap_or("");
    let auth_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(auth_end);
    if authority.contains('@') {
        return err("credentials", "Address contains a username/password; refused for safety.");
    }
    let (path, query) = match tail.split_once('?') {
        Some((p, q)) => (p, q),
        None => (tail, ""),
    };
    let path = if path.is_empty() { "/" } else { path };
    let (raw_host, port) = split_authority(authority)?;
    if raw_host.is_empty() {
        return err("no_host", "Address has no host.");
    }
    let host = if raw_host.contains(':') {
        raw_host.to_lowercase() // IPv6 literal; validated by `check_static`
    } else {
        ascii_host(&raw_host)?
    };
    let shown_host = if host.contains(':') { format!("[{host}]") } else { host.clone() };
    let mut text = format!("{scheme}://{shown_host}");
    if let Some(p) = port {
        text.push_str(&format!(":{p}"));
    }
    text.push_str(path);
    if !query.is_empty() {
        text.push('?');
        text.push_str(query);
    }
    Ok(CleanUrl {
        scheme,
        host,
        port,
        path: path.to_owned(),
        query: query.to_owned(),
        text,
    })
}

// ---- SSRF ----------------------------------------------------------------

fn v4_blocked(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    a == 0
        || a == 10
        || a == 127
        || (a == 100 && (64..=127).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 0 && c == 2)
        || (a == 192 && b == 88 && c == 99)
        || (a == 192 && b == 168)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224
}

/// True for every non-global address (private, loopback, link-local, shared, reserved, multicast, ...).
pub fn ip_blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4_blocked(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return v4_blocked(mapped);
            }
            let s = v6.segments();
            let global_unicast = (s[0] & 0xe000) == 0x2000;
            let special = (s[0] == 0x2001 && s[1] < 0x0200) // 2001::/23 incl. Teredo, benchmarking
                || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
                || s[0] == 0x2002 // 6to4
                || (s[0] == 0x3fff && s[1] < 0x1000); // documentation 3fff::/20
            !global_unicast || special
        }
    }
}

/// The address Iranian ISPs return for blocked sites (`10.10.34.0/24`).
pub fn is_censorship_ip(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.octets()[..3] == [10, 10, 34])
}

fn ambiguous_numeric(host: &str) -> bool {
    let last = host.trim_end_matches('.').rsplit('.').next().unwrap_or("");
    let numeric = !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit());
    let hex = last.len() > 2
        && last.starts_with("0x")
        && last[2..].bytes().all(|b| b.is_ascii_hexdigit());
    numeric || hex
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostVerdict {
    /// A public literal address: nothing to resolve.
    LiteralAllowed,
    /// A name: the adapter must resolve it and pass the answer to `check_resolved`.
    NeedsDns,
}

/// Everything that can be decided without DNS. Run for the first URL and for every redirect hop.
pub fn check_static(url: &CleanUrl) -> Result<HostVerdict, GuardError> {
    let port = url.effective_port();
    if !ALLOWED_PORTS.contains(&port) {
        return err("port", &format!("Port {port} is not allowed (ordinary web ports only)."));
    }
    let host = url.host.trim_end_matches('.');
    if let Ok(ip) = host.parse::<IpAddr>() {
        return if ip_blocked(ip) {
            err("private_ip", "Local/private (internal) addresses are not allowed.")
        } else {
            Ok(HostVerdict::LiteralAllowed)
        };
    }
    if host.contains(':') {
        return err("invalid_url", "Address is invalid."); // a bracketed non-address
    }
    if host == "localhost" || BAD_SUFFIXES.iter().any(|s| host.ends_with(s)) || !host.contains('.') {
        return err("local_network", "Access to localhost and internal networks is not allowed.");
    }
    if ambiguous_numeric(host) {
        return err("ambiguous_ip", "Numeric host spellings are not allowed; use a normal name or dotted address.");
    }
    Ok(HostVerdict::NeedsDns)
}

/// Check the DNS answer (and later the real peer address). `proxy` = a system proxy resolves for us, so a
/// censorship-redirect answer is not evidence about the real destination.
pub fn check_resolved(addrs: &[IpAddr], proxy: bool) -> Result<(), GuardError> {
    if addrs.is_empty() {
        return err("dns", "Site name could not be resolved.");
    }
    for ip in addrs {
        if is_censorship_ip(*ip) {
            if proxy {
                continue;
            }
            return err("censored", "This site is filtered on your network (DNS returned a blocking address).");
        }
        if ip_blocked(*ip) {
            return err("private_dns", "This name points at an internal/local address; refused (SSRF).");
        }
    }
    Ok(())
}

// ---- outbound privacy ----------------------------------------------------

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn boundary_before(text: &str, at: usize) -> bool {
    !text[..at].chars().next_back().is_some_and(is_word)
}

fn boundary_after(text: &str, at: usize) -> bool {
    !text[at..].chars().next().is_some_and(is_word)
}

fn run_len(s: &str, class: impl Fn(char) -> bool) -> usize {
    s.chars().take_while(|c| class(*c)).map(char::len_utf8).sum()
}

fn token_class(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

/// `\b<prefix>[class]{min,}`
fn prefixed(text: &str, prefix: &str, class: impl Fn(char) -> bool + Copy, min: usize, exact_end: bool) -> bool {
    text.match_indices(prefix).any(|(i, _)| {
        if !boundary_before(text, i) {
            return false;
        }
        let after = &text[i + prefix.len()..];
        let n = run_len(after, class);
        n >= min && (!exact_end || (n == min && boundary_after(text, i + prefix.len() + n)))
    })
}

fn keyword_assignment(text: &str) -> bool {
    let low = text.to_lowercase();
    if low.len() != text.len() {
        return false; // case-mapping changed byte offsets; the structured patterns above still apply
    }
    for kw in ["api_key", "api-key", "api key", "apikey", "secret", "token", "password", "passwd"] {
        for (i, _) in low.match_indices(kw) {
            if !boundary_before(&low, i) || !boundary_after(&low, i + kw.len()) {
                continue;
            }
            let rest = low[i + kw.len()..].trim_start();
            let Some(rest) = rest.strip_prefix([':', '=']) else {
                continue;
            };
            let rest = rest.trim_start();
            let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest);
            let n = run_len(rest, |c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '+' | '='));
            if n >= 12 {
                return true;
            }
        }
    }
    false
}

/// Does the text carry an API key, token or password? Mirrors Python `_SECRET_PATTERNS` plus the caller's
/// own known secret values (settings keys of 12+ characters).
pub fn contains_secret(text: &str, known_secrets: &[String]) -> bool {
    if known_secrets.iter().any(|s| s.trim().len() >= 12 && text.contains(s.trim())) {
        return true;
    }
    if let Some(b) = text.find("-----BEGIN ") {
        if text[b..].contains("PRIVATE KEY-----") {
            return true;
        }
    }
    prefixed(text, "sk-", token_class, 20, false)
        || prefixed(text, "AIza", token_class, 30, false)
        || prefixed(text, "gsk_", |c| c.is_ascii_alphanumeric(), 20, false)
        || ["ghp_", "gho_", "ghs_", "github_pat_"]
            .iter()
            .any(|p| prefixed(text, p, token_class, 20, false))
        || ["xoxb-", "xoxa-", "xoxp-", "xoxr-", "xoxs-"]
            .iter()
            .any(|p| prefixed(text, p, |c| c.is_ascii_alphanumeric() || c == '-', 10, false))
        || prefixed(text, "AKIA", |c| c.is_ascii_uppercase() || c.is_ascii_digit(), 16, true)
        || has_jwt(text)
        || keyword_assignment(text)
}

fn has_jwt(text: &str) -> bool {
    text.match_indices("eyJ").any(|(i, _)| {
        if !boundary_before(text, i) {
            return false;
        }
        let body = &text[i + 3..];
        let a = run_len(body, token_class);
        if a < 15 || !body[a..].starts_with('.') {
            return false;
        }
        let body = &body[a + 1..];
        let b = run_len(body, token_class);
        if b < 15 || !body[b..].starts_with('.') {
            return false;
        }
        run_len(&body[b + 1..], token_class) >= 10
    })
}

/// Remove every non-overlapping match of `matcher` (returns the match length in chars at that index).
fn scrub(text: &str, matcher: impl Fn(&[char], usize) -> Option<usize>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        match matcher(&chars, i) {
            Some(n) if n > 0 => {
                out.push(' ');
                i += n;
            }
            _ => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

fn path_stop(c: char) -> bool {
    c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '|')
}

fn count(chars: &[char], from: usize, class: impl Fn(char) -> bool) -> usize {
    chars[from.min(chars.len())..].iter().take_while(|c| class(**c)).count()
}

fn match_path(c: &[char], i: usize) -> Option<usize> {
    if c[i].is_ascii_alphabetic() && c.get(i + 1) == Some(&':') && c.get(i + 2) == Some(&'\\') {
        let n = count(c, i + 3, |x| !path_stop(x));
        if n >= 2 {
            return Some(3 + n);
        }
    }
    if c[i] == '\\' && c.get(i + 1) == Some(&'\\') {
        let h = count(c, i + 2, |x| is_word(x) || matches!(x, '.' | '$' | '-'));
        if h >= 1 && c.get(i + 2 + h) == Some(&'\\') {
            let n = count(c, i + 3 + h, |x| !path_stop(x));
            if n >= 1 {
                return Some(3 + h + n);
            }
        }
    }
    for prefix in ["/Users/", "/home/"] {
        let p: Vec<char> = prefix.chars().collect();
        if c[i..].starts_with(&p) {
            let n = count(c, i + p.len(), |x| !path_stop(x));
            if n >= 1 {
                return Some(p.len() + n);
            }
        }
    }
    None
}

fn match_email(c: &[char], i: usize) -> Option<usize> {
    let local = count(c, i, |x| is_word(x) || matches!(x, '.' | '+' | '-'));
    if local == 0 || c.get(i + local) != Some(&'@') {
        return None;
    }
    let d = i + local + 1;
    let label = count(c, d, |x| is_word(x) || x == '-');
    if label == 0 || c.get(d + label) != Some(&'.') {
        return None;
    }
    let tail = count(c, d + label + 1, |x| is_word(x) || matches!(x, '.' | '-'));
    (tail >= 2).then_some(local + 1 + label + 1 + tail)
}

fn match_local_ip(c: &[char], i: usize) -> Option<usize> {
    if i > 0 && is_word(c[i - 1]) {
        return None;
    }
    let mut pos = i;
    let mut groups: Vec<u32> = Vec::new();
    for g in 0..4 {
        let n = count(c, pos, |x| x.is_ascii_digit()).min(3);
        if n == 0 {
            return None;
        }
        groups.push(c[pos..pos + n].iter().collect::<String>().parse().ok()?);
        pos += n;
        if g < 3 {
            if c.get(pos) != Some(&'.') {
                return None;
            }
            pos += 1;
        }
    }
    if c.get(pos).is_some_and(|x| is_word(*x)) {
        return None;
    }
    let local = match (groups[0], groups[1]) {
        (10, _) | (127, _) => true,
        (192, 168) => true,
        (172, b) => (16..=31).contains(&b),
        _ => false,
    };
    local.then_some(pos - i)
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text that may be sent to a search engine: refused when it holds a key/password, private details
/// (file paths, e-mail addresses, LAN addresses) are removed.
pub fn safe_query(query: &str, known_secrets: &[String], limit: usize) -> Result<String, GuardError> {
    let q = collapse(query);
    if q.is_empty() {
        return err("empty_query", "Search phrase is empty.");
    }
    if contains_secret(&q, known_secrets) {
        return err("secret_in_query", "Search phrase looked like an API key/password and was not sent.");
    }
    let q = collapse(&scrub(&scrub(&scrub(&q, match_path), match_email), match_local_ip));
    if q.chars().count() < 2 {
        return err("query_empty_after_scrub", "Nothing is left to search after removing private details.");
    }
    Ok(q.chars().take(limit).collect())
}

fn secret_query_param(url: &str) -> bool {
    const NAMES: [&str; 16] = [
        "api_key", "api-key", "apikey", "key", "token", "access_token", "access-token", "accesstoken", "secret",
        "password", "passwd", "pwd", "auth", "authorization", "session", "sid",
    ];
    const MORE: [&str; 3] = ["signature", "sig", "credential"];
    let low = url.to_lowercase();
    let Some((_, q)) = low.split_once('?') else {
        return false;
    };
    q.split('&').any(|pair| {
        let Some((name, value)) = pair.split_once('=') else {
            return false;
        };
        (NAMES.contains(&name) || MORE.contains(&name)) && value.chars().count() >= 6
    })
}

/// `clean_url` plus: refuse any address that carries a key/token/password, a local file path or an e-mail.
pub fn safe_url(url: &str, known_secrets: &[String]) -> Result<CleanUrl, GuardError> {
    let cleaned = clean_url(url)?;
    if contains_secret(&cleaned.text, known_secrets) || secret_query_param(&cleaned.text) {
        return err("secret_in_url", "Address contains a key/token/password and was not opened.");
    }
    let chars: Vec<char> = cleaned.text.chars().collect();
    let private = (0..chars.len()).any(|i| match_path(&chars, i).is_some() || match_email(&chars, i).is_some());
    if private {
        return err("private_in_url", "Address contains a file path or private e-mail and was not opened.");
    }
    Ok(cleaned)
}
