use kira_news::posts::*;
use kira_news::store::NewItem;
use serde_json::json;

fn src(url: &str, cat: &str, label: &str) -> NewItem {
    NewItem {
        title: format!("t {url}"),
        url: url.into(),
        category: cat.into(),
        source_label: label.into(),
        published_at: "2026-12-09T10:00:00Z".into(),
        ..Default::default()
    }
}

#[test]
fn output_parsing_tolerates_fences_and_rejects_garbage() {
    let ok = parse_posts(
        "```json\n{\"posts\":[{\"title\":\"a\",\"body\":\"b\",\"source_ids\":[0]}]}\n```",
    )
    .unwrap();
    assert_eq!(ok.len(), 1);
    assert_eq!(
        parse_posts("[{\"title\":\"a\",\"body\":\"b\"}]")
            .unwrap()
            .len(),
        1
    );
    assert!(parse_posts("sorry, no").is_err());
    assert!(parse_posts("{\"posts\":[{\"title\":1,\"body\":\"b\"}]}").is_err());
    assert_eq!(parse_posts("{\"posts\":[]}").unwrap().len(), 0);
}

#[test]
fn posts_bind_to_real_sources_and_urls_are_never_model_supplied() {
    let sources = vec![
        src("https://a.example/1?utm_x=1", "gaming_news", "IGN"),
        src("https://b.example/2", "gaming_news", "PC Gamer"),
    ];
    let g = vec![
        json!({"source_ids": [0, 1, 7, 0], "title": "تیتر", "body": "متن", "confidence": "confirmed", "sentiment": "positive", "url": "https://evil.example"}),
    ];
    let p = prepare_posts(&sources, &g).unwrap();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].url, "https://a.example/1");
    assert!(p[0].is_post && p[0].processed);
    assert!(
        p[0].summary.contains("سطح اطمینان: تأییدشده") && p[0].summary.contains("حس خبر: مثبت")
    );
    assert!(p[0].summary.contains("https://b.example/2") && !p[0].summary.contains("evil"));
    assert_eq!(p[0].source_label, "IGN، PC Gamer");
}

#[test]
fn confidence_is_capped_by_source_quality() {
    let one = vec![src("https://a.example/1", "gaming_news", "IGN")];
    let g = vec![json!({"source_ids": [0], "title": "t", "body": "b", "confidence": "confirmed"})];
    assert!(
        prepare_posts(&one, &g).unwrap()[0]
            .summary
            .contains("گزارش‌شده"),
        "one host cannot be confirmed"
    );
    let rumor = vec![
        src("https://a.example/1", "gaming_rumor", "Reddit"),
        src("https://b.example/2", "gaming_rumor", "X"),
    ];
    let g =
        vec![json!({"source_ids": [0, 1], "title": "t", "body": "b", "confidence": "confirmed"})];
    assert!(prepare_posts(&rumor, &g).unwrap()[0]
        .summary
        .contains("تأییدنشده"));
    let bad = vec![json!({"source_ids": [9], "title": "t", "body": "b"})];
    assert!(prepare_posts(&one, &bad).is_err());
}

#[test]
fn prompts_treat_sources_as_data_and_carry_the_ids() {
    let (system, user) = build_prompts(
        "ren",
        &[src("https://a.example/1", "crypto", "X")],
        &[("old".into(), "s".into())],
        "voice",
    );
    assert!(
        system.contains("untrusted")
            && system.contains("Never create or rewrite URLs")
            && system.contains("رن")
    );
    assert!(
        user.contains("\"id\":0") && user.contains("already_published") && user.contains("old")
    );
}
