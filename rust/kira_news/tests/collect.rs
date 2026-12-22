use kira_news::collect::{collect_sources, is_gaming_news};
use kira_news::fetch::Guard;
use kira_news::sources::Source;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

fn serve(body: &'static str, n: usize) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/feed", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for _ in 0..n {
            if let Ok((mut c, _)) = l.accept() {
                c.set_read_timeout(Some(Duration::from_millis(300))).ok();
                let mut b = [0u8; 2048];
                let _ = c.read(&mut b);
                let _ = c.write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        }
    });
    url
}

#[test]
fn gaming_filter_matches_whole_words_only() {
    assert!(is_gaming_news("New Xbox price", ""));
    assert!(is_gaming_news("Steam sale", "") && is_gaming_news("big esports final", ""));
    assert!(
        !is_gaming_news("Steamship tariffs", "")
            && !is_gaming_news("Inflation falls", "central bank")
    );
}

#[test]
fn one_dead_feed_does_not_block_the_others() {
    let url: &'static str = Box::leak(
        serve("<rss><channel><item><title>Hello</title><link>https://a.example/1</link></item></channel></rss>", 1).into_boxed_str(),
    );
    let good = Source {
        character: "kira",
        category: "gaming_news",
        label: "Good",
        url,
        health_filter: false,
        google: None,
    };
    let dead = Source {
        character: "kira",
        category: "gaming_news",
        label: "Dead",
        url: "http://127.0.0.1:1/x",
        health_filter: false,
        google: None,
    };
    let (items, errors) = collect_sources(&[dead, good], Guard::permissive_for_tests());
    assert_eq!(items.len(), 1);
    assert_eq!(
        (items[0].category.as_str(), items[0].source_label.as_str()),
        ("gaming_news", "Good")
    );
    assert_eq!(errors, vec!["Dead: unreachable".to_owned()]);
}
