use kira_news::fetch::{fetch, is_public, Guard};
use kira_news::sources::{for_character, is_health_text, SOURCES};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpListener};
use std::time::Duration;

fn serve(responses: Vec<String>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for r in responses {
            if let Ok((mut c, _)) = l.accept() {
                c.set_read_timeout(Some(Duration::from_millis(300))).ok();
                let mut b = [0u8; 4096];
                let _ = c.read(&mut b);
                let _ = c.write_all(r.as_bytes());
            }
        }
    });
    url
}

#[test]
fn private_and_special_addresses_are_refused() {
    for ip in [
        "127.0.0.1",
        "10.0.0.5",
        "192.168.1.1",
        "172.16.0.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "::1",
        "fc00::1",
        "fe80::1",
        "::ffff:127.0.0.1",
        "2002:7f00:0001::1",
        "2002:0a00:0001::1",
        "2002:a9fe:0101::1",
    ] {
        assert!(!is_public(ip.parse::<IpAddr>().unwrap()), "{ip}");
    }
    for ip in ["8.8.8.8", "93.184.216.34", "2606:4700::1111"] {
        assert!(is_public(ip.parse::<IpAddr>().unwrap()), "{ip}");
    }
}

#[test]
fn strict_guard_blocks_loopback_even_when_the_server_exists() {
    let url = serve(vec![
        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".into(),
    ]);
    assert_eq!(
        fetch(&url, Guard::strict(), 1000, Duration::from_secs(2)).unwrap_err(),
        "port_not_allowed"
    );
    assert_eq!(
        fetch(
            "https://127.0.0.1/x",
            Guard::strict(),
            1000,
            Duration::from_secs(2)
        )
        .unwrap_err(),
        "unreachable"
    );
    assert_eq!(
        fetch(
            "file:///etc/passwd",
            Guard::strict(),
            1000,
            Duration::from_secs(2)
        )
        .unwrap_err(),
        "unsupported_scheme"
    );
}

#[test]
fn downloads_follow_bounded_redirects_and_cap_the_size() {
    let url = serve(vec![
        "HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .into(),
        "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello".into(),
    ]);
    let ok = fetch(
        &url,
        Guard::permissive_for_tests(),
        1000,
        Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(ok, b"hello");
    let big = serve(vec![
        "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n01234567890123456789"
            .into(),
    ]);
    assert_eq!(
        fetch(
            &big,
            Guard::permissive_for_tests(),
            10,
            Duration::from_secs(2)
        )
        .unwrap_err(),
        "too_large"
    );
    let loopy = serve(vec![
            "HTTP/1.1 302 Found\r\nLocation: /a\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .into();
            4
        ]);
    assert_eq!(
        fetch(
            &loopy,
            Guard::permissive_for_tests(),
            10,
            Duration::from_secs(2)
        )
        .unwrap_err(),
        "too_many_redirects"
    );
}

#[test]
fn every_character_has_sources_and_google_urls_are_encoded() {
    for c in ["kira", "ren", "mika"] {
        assert!(!for_character(c).is_empty(), "{c}");
    }
    assert_eq!(SOURCES.len(), 44);
    let g = SOURCES.iter().find(|s| s.is_google()).unwrap().feed_url();
    assert!(
        g.starts_with("https://news.google.com/rss/search?q=")
            && g.contains("when%3A7d")
            && !g.contains(' ')
    );
    assert!(SOURCES.iter().all(|s| s.feed_url().starts_with("https://")));
    assert!(is_health_text("واکسن جدید") && !is_health_text("football results"));
}
