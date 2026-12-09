use searchspool::config::Config;
use searchspool::engine::Engine;
use searchspool::model::{Category, Mode};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct MockServer {
    base: String,
    search_hits: Arc<AtomicUsize>,
}

async fn start_mock() -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let search_hits = Arc::new(AtomicUsize::new(0));
    let hits = search_hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let hits = hits.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let (status, ctype, body): (&str, &str, String) = if path.starts_with("/search") {
                    hits.fetch_add(1, Ordering::SeqCst);
                    ("200 OK", "application/json", r#"{"results":[
                        {"url":"https://example.com/tokio","title":"Tokio runtime","content":"Tokio async runtime documentation and guides","publishedDate":"2026-01-15"},
                        {"url":"https://example.com/rust-async","title":"Rust async","content":"Async Rust with futures and executors explained"}
                    ]}"#.to_string())
                } else if path.starts_with("/redir") {
                    ("302 Found", "text/html", String::new())
                } else if path.starts_with("/robots.txt") {
                    (
                        "200 OK",
                        "text/plain",
                        "User-agent: *\nDisallow: /blocked\n".to_string(),
                    )
                } else if path.starts_with("/blocked") || path.starts_with("/page") {
                    ("200 OK", "text/html", page_html())
                } else {
                    ("404 Not Found", "text/plain", "nope".into())
                };
                let extra = if path.starts_with("/redir") {
                    "Location: /page\r\n"
                } else {
                    ""
                };
                let resp = format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n{extra}\r\n{body}", body.len());
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    MockServer {
        base: format!("http://127.0.0.1:{port}"),
        search_hits,
    }
}

fn page_html() -> String {
    "<html><head><title>Tokio Docs</title></head><body><nav>junk nav</nav><article><h1>Tokio runtime</h1><p>Tokio is an asynchronous runtime for the Rust programming language, providing networking and task scheduling.</p><pre>#[tokio::main] async fn main() { run().await }</pre></article></body></html>".to_string()
}

fn test_cfg(mock: &MockServer) -> Config {
    Config {
        searxng_urls: vec![mock.base.clone()],
        allow_private_addrs: true, // test server is loopback, host-side config only
        respect_robots: true,
        ..Default::default()
    }
}

#[tokio::test]
async fn search_via_mock_searxng_and_cache() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let out = engine
        .web_search(
            "tokio async",
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            None,
        )
        .await
        .unwrap();
    assert!(!out.cache_hit);
    assert!(out.text.contains("tokio"), "{}", out.text);
    assert!(out.text.contains("example.com/tokio"));
    let out2 = engine
        .web_search(
            "tokio async",
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            None,
        )
        .await
        .unwrap();
    assert!(
        out2.cache_hit,
        "second identical search must be a cache hit"
    );
    assert_eq!(mock.search_hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn concurrent_identical_searches_coalesce() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let mut futs = Vec::new();
    for _ in 0..8 {
        futs.push(engine.web_search(
            "tokio async",
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            None,
        ));
    }
    let results = futures_util::future::join_all(futs).await;
    assert!(results.iter().all(|r| r.is_ok()), "{results:?}");
    assert_eq!(
        mock.search_hits.load(Ordering::SeqCst),
        1,
        "singleflight must coalesce to 1 upstream call"
    );
}

#[tokio::test]
async fn fetch_page_redirect_and_robots() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let out = engine
        .web_fetch(
            &format!("{}/page", mock.base),
            Some("tokio"),
            Some(1000),
            None,
        )
        .await
        .unwrap();
    assert!(
        out.text.contains("Tokio is an asynchronous runtime"),
        "{}",
        out.text
    );
    assert!(
        out.text.contains("UNTRUSTED"),
        "prompt-injection delimiter required"
    );
    // redirect followed to /page
    let out = engine
        .web_fetch(&format!("{}/redir", mock.base), None, Some(1000), None)
        .await
        .unwrap();
    assert!(out.text.contains("Tokio"));
    // robots.txt disallow enforced
    let err = engine
        .web_fetch(&format!("{}/blocked", mock.base), None, None, None)
        .await
        .unwrap_err();
    assert!(err.contains("robots"), "err: {err}");
}

#[tokio::test]
async fn ssrf_private_addresses_refused_by_default() {
    let mock = start_mock().await;
    let mut cfg = test_cfg(&mock);
    cfg.allow_private_addrs = false;
    cfg.respect_robots = false;
    let engine = Engine::build_in_memory(cfg).unwrap();
    let err = engine
        .web_fetch(&format!("{}/page", mock.base), None, None, None)
        .await
        .unwrap_err();
    assert!(
        err.contains("non-public") || err.contains("refused"),
        "err: {err}"
    );
    // metadata / loopback literals refused before any network policy bypass
    let err = engine
        .web_fetch("http://169.254.169.254/latest/meta-data/", None, None, None)
        .await
        .unwrap_err();
    assert!(
        err.contains("non-public") || err.contains("refused"),
        "err: {err}"
    );
    let err = engine
        .web_fetch("file:///etc/passwd", None, None, None)
        .await
        .unwrap_err();
    assert!(err.contains("scheme"), "err: {err}");
}

#[tokio::test]
async fn transport_errors_do_not_leak_url_secrets() {
    // Review H-1 regression: reqwest error Display embeds the full request
    // URL (query string). Engine errors must be generic — no credentials,
    // no query text, no configured-base secrets.
    let cfg = Config {
        searxng_urls: vec!["http://user:SECRETTOKEN@127.0.0.1:59998".into()],
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let err = engine
        .web_search(
            "secretquerytext",
            Some(5),
            Category::General,
            None,
            Mode::Fast,
            None,
        )
        .await
        .unwrap_err();
    assert!(!err.contains("SECRETTOKEN"), "secret leaked: {err}");
    assert!(!err.contains("secretquerytext"), "query leaked: {err}");
    assert!(!err.contains("user:"), "userinfo leaked: {err}");
    assert!(!err.contains("q="), "query string leaked: {err}");
}
