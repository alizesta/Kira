use kira_app::netguard::*;
use std::net::IpAddr;

fn clean(u: &str) -> CleanUrl {
    clean_url(u).unwrap_or_else(|e| panic!("{u}: {e}"))
}
fn code(u: &str) -> &'static str {
    clean_url(u).err().map(|e| e.code).unwrap_or("ok")
}
fn verdict(u: &str) -> Result<HostVerdict, &'static str> {
    check_static(&clean(u)).map_err(|e| e.code)
}
fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

#[test]
fn addresses_are_normalised() {
    assert_eq!(clean("example.com").text, "https://example.com/");
    assert_eq!(clean("  <HTTP://Example.COM:8080/a/b?x=1#frag>  ").text, "http://example.com:8080/a/b?x=1");
    assert_eq!(clean("localhost:8080/x").host, "localhost"); // host:port, not a scheme
    assert_eq!(clean("https://example.com").path, "/");
    assert_eq!(clean("https://example.com?q=1").query, "q=1");
    assert_eq!(clean("https://[2606:4700::1111]/p").text, "https://[2606:4700::1111]/p");
    assert_eq!(clean("https://[2606:4700::1111]:8443/p").port, Some(8443));
    assert_eq!(clean("https://example.com:/p").port, None);
    assert_eq!(clean("https://münchen.de/x").host, "xn--mnchen-3ya.de");
    assert_eq!(clean("https://BÜCHER.example").host, "xn--bcher-kva.example");
    assert_eq!(clean("https://例え.jp").host, "xn--r8jz45g.jp");
    assert!(clean("https://ایران.ir").host.starts_with("xn--"));
}

#[test]
fn malformed_and_dangerous_addresses_are_refused() {
    assert_eq!(code(""), "empty_url");
    assert_eq!(code("   "), "empty_url");
    assert_eq!(code("javascript:alert(1)"), "scheme");
    assert_eq!(code("mailto:a@b.com"), "scheme");
    assert_eq!(code("ftp://example.com"), "scheme");
    assert_eq!(code("file:///etc/passwd"), "scheme");
    assert_eq!(code("https://user:pw@example.com"), "credentials");
    assert_eq!(code("https://example.com@evil.com/"), "credentials");
    assert_eq!(code("https:///path"), "no_host");
    assert_eq!(code("https://example.com:99999/"), "invalid_url");
    assert_eq!(code("https://example.com:abc/"), "invalid_url");
    assert_eq!(code("https://[::1/"), "invalid_url");
    assert_eq!(code("https://exa mple.com"), "invalid_url");
    assert_eq!(code("https://exa\tmple.com"), "invalid_url");
    assert_eq!(code("https://exa%6Dple.com/"), "bad_host");
    assert_eq!(code("https://exa\\mple.com/"), "bad_host");
    assert_eq!(code(&format!("https://{}.com", "a".repeat(64))), "bad_host");
    assert_eq!(code(&format!("https://example.com/{}", "a".repeat(5000))), "invalid_url");
}

#[test]
fn local_and_private_destinations_never_pass() {
    for u in [
        "http://localhost/", "http://LOCALHOST./", "http://localhost:8080/", "http://printer.local/",
        "http://api.internal/", "http://nas.lan/", "http://router.home.arpa/", "http://intranet/",
        "http://metadata.localdomain/", "http://corp/", "http://foo.localhost/",
    ] {
        assert_eq!(verdict(u), Err("local_network"), "{u}");
    }
    for u in [
        "http://127.0.0.1/", "http://127.255.255.254/", "http://10.0.0.1/", "http://172.16.0.1/", "http://172.31.255.1/",
        "http://192.168.1.1/", "http://169.254.169.254/latest/meta-data", "http://100.64.0.1/", "http://100.127.255.255/",
        "http://0.0.0.0/", "http://224.0.0.1/", "http://255.255.255.255/", "http://240.0.0.1/", "http://198.18.0.1/",
        "http://192.0.2.1/", "http://198.51.100.7/", "http://203.0.113.9/", "http://192.0.0.8/",
        "http://[::1]/", "http://[::]/", "http://[fe80::1]/", "http://[fc00::1]/", "http://[fd12:3456::1]/",
        "http://[ff02::1]/", "http://[::ffff:127.0.0.1]/", "http://[::ffff:10.1.2.3]/", "http://[::ffff:7f00:1]/",
        "http://[2001:db8::1]/", "http://[2001::1]/", "http://[2002:7f00:1::1]/", "http://[64:ff9b::7f00:1]/",
        "http://[fec0::1]/", "http://[100::1]/",
    ] {
        assert_eq!(verdict(u), Err("private_ip"), "{u}");
    }
    // public literals are allowed without DNS; names need DNS
    assert_eq!(verdict("http://93.184.216.34/"), Ok(HostVerdict::LiteralAllowed));
    assert_eq!(verdict("https://[2606:4700:4700::1111]/"), Ok(HostVerdict::LiteralAllowed));
    assert_eq!(verdict("https://172.32.0.1/"), Ok(HostVerdict::LiteralAllowed));
    assert_eq!(verdict("https://100.63.255.255/"), Ok(HostVerdict::LiteralAllowed));
    assert_eq!(verdict("https://example.com/"), Ok(HostVerdict::NeedsDns));
    assert_eq!(verdict("https://xn--mnchen-3ya.de/"), Ok(HostVerdict::NeedsDns));
}

#[test]
fn legacy_numeric_host_spellings_cannot_smuggle_internal_addresses() {
    for u in ["http://0x7f.1/", "http://127.1/", "http://0177.0.0.1/", "http://1.2.3/", "http://example.0x7f/", "http://10.1/"] {
        assert_eq!(verdict(u), Err("ambiguous_ip"), "{u}");
    }
    // single-label forms are refused as "no dot" before the numeric rule is even needed
    for u in ["http://2130706433/", "http://0x7f000001/", "http://017700000001/"] {
        assert!(verdict(u).is_err(), "{u}");
    }
}

#[test]
fn only_ordinary_web_ports_are_allowed() {
    for u in ["https://example.com:22/", "http://example.com:25/", "https://example.com:6379/", "http://93.184.216.34:3306/"] {
        assert_eq!(verdict(u), Err("port"), "{u}");
    }
    for u in ["http://example.com:80/", "https://example.com:443/", "http://example.com:8080/", "https://example.com:8443/"] {
        assert_eq!(verdict(u), Ok(HostVerdict::NeedsDns), "{u}");
    }
    // default port follows the scheme, so http on 443-less names is port 80
    assert_eq!(clean("http://example.com").effective_port(), 80);
    assert_eq!(clean("https://example.com").effective_port(), 443);
}

#[test]
fn dns_answers_and_peers_are_checked() {
    assert!(check_resolved(&[ip("93.184.216.34"), ip("2606:4700:4700::1111")], false).is_ok());
    assert_eq!(check_resolved(&[], false).unwrap_err().code, "dns");
    // one bad record among good ones is enough (DNS rebinding / mixed answers)
    assert_eq!(check_resolved(&[ip("93.184.216.34"), ip("10.0.0.5")], false).unwrap_err().code, "private_dns");
    assert_eq!(check_resolved(&[ip("::ffff:192.168.1.1")], false).unwrap_err().code, "private_dns");
    // Iranian ISP block page address
    assert_eq!(check_resolved(&[ip("10.10.34.35")], false).unwrap_err().code, "censored");
    assert!(check_resolved(&[ip("10.10.34.35")], true).is_ok()); // a proxy resolves the real destination
    assert_eq!(check_resolved(&[ip("10.10.35.1")], true).unwrap_err().code, "private_dns");
    assert!(is_censorship_ip(ip("10.10.34.200")) && !is_censorship_ip(ip("10.10.33.1")));
}

#[test]
fn ip_policy_edges() {
    for blocked in ["0.1.2.3", "100.64.0.0", "169.254.0.1", "172.16.0.0", "172.31.255.255", "192.168.255.255", "224.0.0.0", "::1", "::", "fe80::1"] {
        assert!(ip_blocked(ip(blocked)), "{blocked}");
    }
    for open in ["1.1.1.1", "8.8.8.8", "172.15.255.255", "172.32.0.0", "100.128.0.0", "191.255.255.255", "2606:4700::1", "2a00:1450:4001::1"] {
        assert!(!ip_blocked(ip(open)), "{open}");
    }
}

#[test]
fn secrets_are_detected_in_every_known_shape() {
    let none: Vec<String> = vec![];
    for secret in [
        "sk-abcdefghijklmnopqrstuvwxyz", "key sk-proj_ABCDEFGHIJKLMNOPQRSTUV end",
        "AIzaSyA-1234567890abcdefghijklmnopqrstu", "gsk_abcdefghijklmnopqrstuvwx",
        "ghp_abcdefghijklmnopqrstuvwxyz0123", "github_pat_11ABCDEFG0123456789abcd", "xoxb-1234567890-abcdef",
        "AKIAABCDEFGHIJKLMNOP", "eyJhbGciOiJIUzI1NiIsInR5cCI.eyJzdWIiOiIxMjM0NTY3ODkw.SflKxwRJSMeKKF2QT4fw",
        "-----BEGIN RSA PRIVATE KEY-----\nMIIE...", "api_key = 'abcdef1234567890'", "Password: hunter2hunter2hunter2",
        "TOKEN=abcdef.ghijkl-mnopq", "my api key: abcdefghijklmn12",
    ] {
        assert!(contains_secret(secret, &none), "{secret}");
    }
    for fine in [
        "how to bake bread", "sk-short", "the task-list item", "ask-abcdefghijklmnopqrstuvwxyz", // 'ask-' has no word boundary before 'sk-'
        "AKIAABCDEFGHIJKLMNOPQ", "password reset instructions", "token ring network", "api_key", "secret: short",
    ] {
        assert!(!contains_secret(fine, &none), "{fine}");
    }
    // the app's own configured keys (12+ chars) are always caught, shorter ones ignored
    let known = vec!["my-private-gemini-key".to_owned(), "short".to_owned()];
    assert!(contains_secret("search my-private-gemini-key please", &known));
    assert!(!contains_secret("a short value", &known));
}

#[test]
fn search_phrases_lose_private_details_and_secrets_are_refused() {
    let none: Vec<String> = vec![];
    assert_eq!(safe_query("  best   pizza\n in  town ", &none, 300).unwrap(), "best pizza in town");
    assert_eq!(safe_query("fix error in C:\\Users\\Ali\\Docs\\a.txt please", &none, 300).unwrap(), "fix error in please");
    assert_eq!(safe_query("open \\\\NAS\\share\\secret.docx now", &none, 300).unwrap(), "open now");
    assert_eq!(safe_query("see /home/ali/.ssh/id_rsa for help", &none, 300).unwrap(), "see for help");
    assert_eq!(safe_query("mail ali.x+tag@example.co.uk about rust", &none, 300).unwrap(), "mail about rust");
    assert_eq!(safe_query("router at 192.168.1.1 and 10.0.0.12 and 127.0.0.1 slow", &none, 300).unwrap(), "router at and and slow");
    assert_eq!(safe_query("dns 8.8.8.8 resolver", &none, 300).unwrap(), "dns 8.8.8.8 resolver"); // public IPs stay
    assert_eq!(safe_query("172.32.1.1 stays 172.20.1.1 goes", &none, 300).unwrap(), "172.32.1.1 stays goes");
    assert_eq!(safe_query(&"word ".repeat(100), &none, 12).unwrap(), "word word wo");
    assert_eq!(safe_query("", &none, 300).unwrap_err().code, "empty_query");
    assert_eq!(safe_query("C:\\Users\\Ali\\x", &none, 300).unwrap_err().code, "query_empty_after_scrub");
    assert_eq!(safe_query("a", &none, 300).unwrap_err().code, "query_empty_after_scrub");
    assert_eq!(safe_query("why does sk-abcdefghijklmnopqrstuvwxyz fail", &none, 300).unwrap_err().code, "secret_in_query");
    let known = vec!["configured-key-123456".to_owned()];
    assert_eq!(safe_query("tell configured-key-123456 now", &known, 300).unwrap_err().code, "secret_in_query");
}

#[test]
fn addresses_that_leak_secrets_or_private_data_are_never_opened() {
    let none: Vec<String> = vec![];
    assert!(safe_url("https://example.com/search?q=rust&page=2", &none).is_ok());
    for bad in [
        "https://example.com/?api_key=abcdef123456", "https://example.com/?x=1&token=abcdefg", "https://example.com/?Access_Token=zzzzzzzz",
        "https://example.com/?password=hunter22", "https://example.com/?sig=0123456789", "https://example.com/?key=abcdef",
    ] {
        assert_eq!(safe_url(bad, &none).unwrap_err().code, "secret_in_url", "{bad}");
    }
    assert!(safe_url("https://example.com/?key=abc", &none).is_ok()); // too short to be a secret
    assert!(safe_url("https://example.com/?monkey=abcdefghi", &none).is_ok()); // exact parameter names only
    assert_eq!(safe_url("https://example.com/sk-abcdefghijklmnopqrstuvwxyz", &none).unwrap_err().code, "secret_in_url");
    // like the Python guard, "/Users/..." and "/home/..." are treated as local paths wherever they appear
    assert_eq!(safe_url("https://example.com/files/Users/x", &none).unwrap_err().code, "private_in_url");
    assert!(safe_url("https://example.com/files/users/x", &none).is_ok()); // different case is not a Windows profile
    assert_eq!(safe_url("https://example.com/home/ali/notes", &none).unwrap_err().code, "private_in_url");
    assert_eq!(safe_url("https://example.com/u/ali.x@mail.example.org", &none).unwrap_err().code, "private_in_url");
    assert_eq!(safe_url("https://example.com/?path=C:\\Users\\Ali\\a.txt", &none).unwrap_err().code, "private_in_url");
    // structural refusals still apply
    assert_eq!(safe_url("https://u:p@example.com/", &none).unwrap_err().code, "credentials");
}
