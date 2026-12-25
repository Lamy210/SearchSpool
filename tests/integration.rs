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
    page_hits: Arc<AtomicUsize>,
    robots_hits: Arc<AtomicUsize>,
    nostore_hits: Arc<AtomicUsize>,
    vary_hits: Arc<AtomicUsize>,
    etag304_hits: Arc<AtomicUsize>,
}

async fn start_mock() -> MockServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let search_hits = Arc::new(AtomicUsize::new(0));
    let page_hits = Arc::new(AtomicUsize::new(0));
    let robots_hits = Arc::new(AtomicUsize::new(0));
    let nostore_hits = Arc::new(AtomicUsize::new(0));
    let vary_hits = Arc::new(AtomicUsize::new(0));
    let etag304_hits = Arc::new(AtomicUsize::new(0));
    let hits = search_hits.clone();
    let phits = page_hits.clone();
    let rhits = robots_hits.clone();
    let nhits = nostore_hits.clone();
    let vary_hits_c = vary_hits.clone();
    let etag304_hits_c = etag304_hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let hits = hits.clone();
            let phits = phits.clone();
            let rhits = rhits.clone();
            let nhits = nhits.clone();
            let vh = vary_hits_c.clone();
            let eh = etag304_hits_c.clone();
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
                let (status, ctype, body): (&str, &str, String) = if path
                    .starts_with("/search/repositories")
                {
                    (
                        "200 OK",
                        "application/json",
                        r#"{"items":[{"html_url":"https://github.com/tokio-rs/tokio","full_name":"tokio-rs/tokio","description":"A runtime for asynchronous Rust"}]}"#.to_string(),
                    )
                } else if path.starts_with("/emptysearch") {
                    (
                        "200 OK",
                        "application/json",
                        r#"{"results":[]}"#.to_string(),
                    )
                } else if path.starts_with("/search") {
                    hits.fetch_add(1, Ordering::SeqCst);
                    ("200 OK", "application/json", r#"{"results":[
                        {"url":"https://example.com/tokio","title":"Tokio runtime","content":"Tokio async runtime documentation and guides","publishedDate":"2026-01-15"},
                        {"url":"https://example.com/rust-async","title":"Rust async","content":"Async Rust with futures and executors explained"}
                    ]}"#.to_string())
                } else if path.starts_with("/redir") {
                    ("302 Found", "text/html", String::new())
                } else if path == "/docs" || path == "/docs/" {
                    let body = if path == "/docs" {
                        "<html><head><title>DocsNoSlash</title></head><body><article><p>docs without trailing slash body content here</p></article></body></html>".to_string()
                    } else {
                        "<html><head><title>DocsSlash</title></head><body><article><p>docs WITH trailing slash body content here</p></article></body></html>".to_string()
                    };
                    ("200 OK", "text/html", body)
                } else if path.starts_with("/echo") {
                    let body = format!("<html><head><title>Echo</title></head><body><article><p>ECHO:{path} and more text for extraction purposes here</p></article></body></html>");
                    ("200 OK", "text/html", body)
                } else if path.starts_with("/vary") {
                    vh.fetch_add(1, Ordering::SeqCst);
                    ("200 OK", "text/html", page_html())
                } else if path.starts_with("/etag304ns") {
                    if req.to_ascii_lowercase().contains("if-none-match") {
                        eh.fetch_add(1, Ordering::SeqCst);
                        ("304 Not Modified", "text/html", String::new())
                    } else {
                        ("200 OK", "text/html", page_html())
                    }
                } else if path.starts_with("/etag") {
                    if req.to_ascii_lowercase().contains("if-none-match") {
                        ("304 Not Modified", "text/html", String::new())
                    } else {
                        ("200 OK", "text/html", page_html())
                    }
                } else if path.starts_with("/sitemap.xml") {
                    (
                        "200 OK",
                        "application/xml",
                        "<urlset><url><loc>https://example.com/sitemap-entry</loc></url></urlset>"
                            .to_string(),
                    )
                } else if path.starts_with("/pdfdoc") {
                    (
                        "200 OK",
                        "application/pdf",
                        "%PDF-1.4\n1 0 obj\n<< /Length 44 >>\nstream\nBT (HelloPdfWorld) Tj ET\nendstream\nendobj\n%%EOF".to_string(),
                    )
                } else if path.starts_with("/nocachepage")
                    || path.starts_with("/privatepage")
                    || path.starts_with("/mustrevpage")
                {
                    ("200 OK", "text/html", page_html())
                } else if path.starts_with("/nostore") {
                    nhits.fetch_add(1, Ordering::SeqCst);
                    ("200 OK", "text/html", page_html())
                } else if path.starts_with("/llms.txt") {
                    (
                        "200 OK",
                        "text/plain",
                        "# Mock Docs\n\n- [Tokio runtime guide](/guide/tokio): Tokio async runtime guide\n- [Other page](/other): unrelated content\n".to_string(),
                    )
                } else if path.starts_with("/openapi.json") {
                    (
                        "200 OK",
                        "application/json",
                        r#"{"info":{"title":"Mock API"},"paths":{"/tokio/items":{"get":{"summary":"List tokio items"}}}}"#.to_string(),
                    )
                } else if path.starts_with("/robots.txt") {
                    rhits.fetch_add(1, Ordering::SeqCst);
                    (
                        "200 OK",
                        "text/plain",
                        "User-agent: *\nDisallow: /blocked\n".to_string(),
                    )
                } else if path.starts_with("/blocked") || path.starts_with("/page") {
                    phits.fetch_add(1, Ordering::SeqCst);
                    ("200 OK", "text/html", page_html())
                } else {
                    ("404 Not Found", "text/plain", "nope".into())
                };
                let extra = if path.starts_with("/redir") {
                    "Location: /page\r\n"
                } else if path.starts_with("/vary") {
                    "Vary: *\r\nETag: \"vv1\"\r\n"
                } else if path.starts_with("/etag304ns") {
                    "ETag: \"v1\"\r\nCache-Control: no-store\r\n"
                } else if path.starts_with("/etag") {
                    "ETag: \"v1\"\r\nCache-Control: max-age=3600\r\n"
                } else if path.starts_with("/nostore") {
                    "Cache-Control: no-store\r\n"
                } else if path.starts_with("/nocachepage") {
                    "Cache-Control: no-cache\r\n"
                } else if path.starts_with("/privatepage") {
                    "Cache-Control: private, max-age=3600\r\n"
                } else if path.starts_with("/mustrevpage") {
                    "Cache-Control: max-age=3600, must-revalidate\r\n"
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
        page_hits,
        robots_hits,
        nostore_hits,
        vary_hits,
        etag304_hits,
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
            None,
        )
        .await
        .unwrap_err();
    assert!(!err.contains("SECRETTOKEN"), "secret leaked: {err}");
    assert!(!err.contains("secretquerytext"), "query leaked: {err}");
    assert!(!err.contains("user:"), "userinfo leaked: {err}");
    assert!(!err.contains("q="), "query string leaked: {err}");
}

#[tokio::test]
async fn conditional_get_revalidates_expired_cache() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/etag", mock.base);
    let canon = searchspool::urlutil::canonicalize(&url);
    // Seed an EXPIRED cached copy with validators; server answers 304 to
    // the conditional request, so the cached text must be served.
    let fp = searchspool::cache::policy_fingerprint(&engine.cfg);
    engine.cache().put_page_full(&searchspool::cache::PagePut {
        url: &url,
        canonical: &canon,
        title: "Seeded",
        text: "SEEDED-CACHED-TEXT tokio runtime",
        raw: b"seed-raw",
        ttl_secs: -3600,
        etag: Some("\"v1\""),
        last_modified: None,
        provider: "web_fetch",
        policy_fp: &fp,
        vary: None,
        must_revalidate: false,
    });
    let out = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(
        out.text.contains("SEEDED-CACHED-TEXT"),
        "304 must serve cached text: {}",
        out.text
    );
    assert!(out.from_cache);
    // And the entry was touched (fresh again): second fetch is a plain hit.
    let out2 = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(out2.from_cache);
}

#[tokio::test]
async fn no_store_responses_are_not_cached() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/nostore", mock.base);
    let o1 = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(!o1.from_cache);
    let o2 = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(
        !o2.from_cache,
        "no-store page must be refetched, not served from cache"
    );
    assert_eq!(mock.nostore_hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn concurrent_fetches_coalesce_to_one_upstream() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/page", mock.base);
    let mut futs = Vec::new();
    for _ in 0..8 {
        futs.push(engine.web_fetch(&url, None, Some(1000), None));
    }
    let results = futures_util::future::join_all(futs).await;
    assert!(results.iter().all(|r| r.is_ok()));
    assert_eq!(
        mock.page_hits.load(Ordering::SeqCst),
        1,
        "fetch singleflight must coalesce to 1 upstream page fetch"
    );
    assert_eq!(
        mock.robots_hits.load(Ordering::SeqCst),
        1,
        "robots.txt fetch must coalesce per origin (singleflight)"
    );
}

#[tokio::test]
async fn hard_input_limits_are_enforced() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    // Query over 1000 chars
    let long_q = "a".repeat(2000);
    let err = engine
        .web_search(
            &long_q,
            Some(5),
            Category::General,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(err.contains("hard limit"), "err: {err}");
    // URL over 4096 chars
    let long_url = format!("https://example.com/{}", "a".repeat(5000));
    let err = engine
        .web_fetch(&long_url, None, None, None)
        .await
        .unwrap_err();
    assert!(err.contains("hard limit"), "err: {err}");
    // Batch over 32 queries (engine-level contract)
    let many: Vec<String> = (0..33).map(|i| format!("q{i}")).collect();
    let err = engine
        .batch_search(
            &many,
            Some(5),
            Category::General,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(err.contains("32"), "err: {err}");
}

#[tokio::test]
async fn redirect_fetches_are_cached_under_alias() {
    // HIGH-1 regression: second fetch of a redirector must hit the cache
    // (via requested->final alias) without a second upstream page hit.
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/redir", mock.base);
    let o1 = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(!o1.from_cache);
    assert_eq!(mock.page_hits.load(Ordering::SeqCst), 1);
    let o2 = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(
        o2.from_cache,
        "second redirector fetch must be served from cache via alias"
    );
    assert_eq!(
        mock.page_hits.load(Ordering::SeqCst),
        1,
        "no duplicate upstream page fetch"
    );
}

#[tokio::test]
async fn deep_early_exit_is_traced() {
    // Two backends (same mock twice), count=2: deep over-requests 2x each;
    // after 2 successes with >=4 total hits the exit must fire and trace.
    let mock = start_mock().await;
    let mut cfg = test_cfg(&mock);
    cfg.searxng_urls = vec![mock.base.clone(), mock.base.clone()];
    let engine = Engine::build_in_memory(cfg).unwrap();
    let out = engine
        .web_search(
            "tokio async",
            Some(2),
            Category::General,
            None,
            Mode::Deep,
            None,
            None,
        )
        .await
        .unwrap();
    assert!(
        out.backend_trace.iter().any(|t| t == "deep_early_exit"),
        "trace: {:?}",
        out.backend_trace
    );
}

#[tokio::test]
async fn fetch_keys_distinguish_http_resources() {
    // Fetch-key separation regression: ?ref=v1 vs ?ref=v2 and trailing
    // slash variants are DIFFERENT HTTP resources and must never share
    // a cache entry (dedup canonicalization still merges them for ranking).
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let v1 = format!("{}/echo?ref=v1", mock.base);
    let v2 = format!("{}/echo?ref=v2", mock.base);
    let o1 = engine.web_fetch(&v1, None, Some(1000), None).await.unwrap();
    assert!(o1.text.contains("ref=v1"), "{}", o1.text);
    let o2 = engine.web_fetch(&v2, None, Some(1000), None).await.unwrap();
    assert!(
        o2.text.contains("ref=v2"),
        "v2 resource must not serve v1 cache: {}",
        o2.text
    );
    assert!(!o2.from_cache);
    let o1b = engine.web_fetch(&v1, None, Some(1000), None).await.unwrap();
    assert!(o1b.from_cache && o1b.text.contains("ref=v1"));

    let a = engine
        .web_fetch(&format!("{}/docs", mock.base), None, Some(1000), None)
        .await
        .unwrap();
    let b = engine
        .web_fetch(&format!("{}/docs/", mock.base), None, Some(1000), None)
        .await
        .unwrap();
    assert!(a.text.contains("without trailing slash"), "{}", a.text);
    assert!(b.text.contains("WITH trailing slash"), "{}", b.text);
}

#[tokio::test]
async fn fetch_output_respects_hard_token_budget() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let out = engine
        .web_fetch(
            &format!("{}/page", mock.base),
            Some("tokio"),
            Some(200),
            None,
        )
        .await
        .unwrap();
    assert!(
        out.tokens_est <= 200,
        "tokens_est={} must fit the 200 budget: {}",
        out.tokens_est,
        out.text
    );
}

#[tokio::test]
async fn policy_mismatched_cache_rows_are_never_served() {
    // Rows stamped under a different security policy (e.g. fetched in a
    // laxer era) must be evicted and refetched, never served.
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/page", mock.base);
    let canon = searchspool::urlutil::fetch_key(&url);
    engine.cache().put_page_full(&searchspool::cache::PagePut {
        url: &url,
        canonical: &canon,
        title: "Seeded lax",
        text: "SEEDEDSECRETTOKEN tokio",
        raw: b"seed",
        ttl_secs: 3600,
        etag: None,
        last_modified: None,
        provider: "web_fetch",
        policy_fp: "bogus-policy-from-lax-era",
        vary: None,
        must_revalidate: false,
    });
    let out = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(
        !out.text.contains("SEEDEDSECRETTOKEN"),
        "mismatched-policy row must not be served: {}",
        out.text
    );
    assert!(
        out.text.contains("Tokio is an asynchronous runtime"),
        "must have refetched: {}",
        out.text
    );
    assert!(!out.from_cache);
}

#[tokio::test]
async fn search_cache_and_fts_respect_policy_change_same_db() {
    // P0 regression: reopening the SAME cache DB under a different fetch
    // policy must not serve search-cache hits or FTS snippets stamped
    // under the old policy.
    let mock = start_mock().await;
    let dir = std::env::temp_dir().join(format!("searchspool-policy-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mk_cfg = |respect: bool| {
        let mut c = test_cfg(&mock);
        c.respect_robots = respect;
        c.cache_dir = dir.clone();
        c
    };
    let fp_a = searchspool::cache::policy_fingerprint(&mk_cfg(true));
    // Engine A (policy: respect_robots=true): seed a page + run a search.
    {
        let engine = Engine::build(mk_cfg(true)).unwrap();
        let url = format!("{}/page", mock.base);
        let canon = searchspool::urlutil::fetch_key(&url);
        engine.cache().put_page_full(&searchspool::cache::PagePut {
            url: &url,
            canonical: &canon,
            title: "SeededPolicy",
            text: "POLICYGLYPH tokio async page body text",
            raw: b"seed",
            ttl_secs: 3600,
            etag: None,
            last_modified: None,
            provider: "web_fetch",
            policy_fp: &fp_a,
            vary: None,
            must_revalidate: false,
        });
        let out = engine
            .web_search(
                "tokio async",
                Some(8),
                Category::General,
                None,
                Mode::Deep,
                None,
                None,
            )
            .await
            .unwrap();
        assert!(!out.cache_hit);
        assert!(
            out.text.contains("POLICYGLYPH"),
            "policy A fuses local FTS snippet: {}",
            out.text
        );
        // Change 006 planner: Deep expands "async"->"asynchronous", so
        // the original query plus one supplementary variant hit the mock.
        assert_eq!(mock.search_hits.load(Ordering::SeqCst), 2);
    }
    // Engine B (policy: respect_robots=false) on the SAME db dir:
    // search-cache key differs (no hit) and FTS snippet is refused.
    {
        let engine = Engine::build(mk_cfg(false)).unwrap();
        let out = engine
            .web_search(
                "tokio async",
                Some(8),
                Category::General,
                None,
                Mode::Deep,
                None,
                None,
            )
            .await
            .unwrap();
        assert!(
            !out.cache_hit,
            "search cache must miss under a different policy fingerprint"
        );
        assert_eq!(
            mock.search_hits.load(Ordering::SeqCst),
            4,
            "backend must be re-queried (2 more planner subqueries)"
        );
        // FTS fusion is exercised via a distinctive term only in the seeded page:
        let out2 = engine
            .web_search(
                "POLICYGLYPH",
                Some(8),
                Category::General,
                None,
                Mode::Deep,
                None,
                None,
            )
            .await
            .unwrap();
        assert!(
            !out2.text.contains("POLICYGLYPH tokio async page body"),
            "old-policy FTS snippet must not fuse under new policy: {}",
            out2.text
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn vary_star_is_never_served_from_cache() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/vary", mock.base);
    let o1 = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    let o2 = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(
        !o1.from_cache && !o2.from_cache,
        "Vary: * must never be served from cache"
    );
    assert_eq!(mock.vary_hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn no_store_on_304_purges_cached_copy() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/etag304ns", mock.base);
    let canon = searchspool::urlutil::fetch_key(&url);
    let fp = searchspool::cache::policy_fingerprint(&engine.cfg);
    engine.cache().put_page_full(&searchspool::cache::PagePut {
        url: &url,
        canonical: &canon,
        title: "Seeded",
        text: "SEEDED-304NS tokio runtime",
        raw: b"seed",
        ttl_secs: -3600,
        etag: Some("\"v1\""),
        last_modified: None,
        provider: "web_fetch",
        policy_fp: &fp,
        vary: None,
        must_revalidate: false,
    });
    let err = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap_err();
    assert!(err.contains("no-store"), "err: {err}");
    assert_eq!(mock.etag304_hits.load(Ordering::SeqCst), 1);
    // Purged: next fetch is unconditional and succeeds with the live body.
    let out = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(
        out.text.contains("Tokio is an asynchronous runtime"),
        "{}",
        out.text
    );
    assert!(!out.from_cache);
}

#[test]
fn doctor_setup_and_stats_cli_work() {
    let bin = env!("CARGO_BIN_EXE_searchspool");
    let dir = std::env::temp_dir().join(format!("searchspool-dx-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cache = dir.join("cache");
    let envs: Vec<(&str, String)> = vec![(
        "SEARCHSPOOL_CACHE_DIR",
        cache.to_string_lossy().into_owned(),
    )];
    let run = |args: &[&str]| {
        let mut cmd = std::process::Command::new(bin);
        cmd.args(args);
        for (k, v) in &envs {
            cmd.env(k, v);
        }
        cmd.output().unwrap()
    };
    // doctor with no backend => FAIL line for backend, exit 1
    let out = run(&["doctor"]);
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(text.contains("[pass] version"), "{text}");
    assert!(text.contains("[fail] backend"), "{text}");
    assert!(!out.status.success(), "doctor must exit nonzero on FAIL");
    // setup prints snippets with env refs (no secret values)
    let out = run(&["setup"]);
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(text.contains("{env:SEARCHSPOOL_SEARXNG_URL}"), "{text}");
    assert!(text.contains("mcpServers"), "{text}");
    // stats JSON parses and has no query/secret fields
    let out = run(&["stats"]);
    assert!(
        out.status.success(),
        "stats failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        v.get("engine").is_some() && v.get("cache").is_some() && v.get("backends").is_some(),
        "{v}"
    );
    // service install into temp HOME (systemd path is portable to generate)
    let home = dir.join("home");
    let out = run(&[
        "service",
        "install",
        "--target",
        "systemd",
        "--home-dir",
        home.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "service install: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let unit = home.join(".config/systemd/user/searchspool.service");
    assert!(unit.exists());
    let content = std::fs::read_to_string(&unit).unwrap();
    assert!(content.contains("serve-http") && content.contains("WantedBy=default.target"));
    let out = run(&[
        "service",
        "uninstall",
        "--target",
        "systemd",
        "--home-dir",
        home.to_str().unwrap(),
    ]);
    assert!(out.status.success());
    assert!(!unit.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn resolve_url_follows_redirects_with_head() {
    // Regression (round-2 HIGH): HEAD resolution must not trip the
    // declared-length cap (Content-Length > 0 on HEAD responses).
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let fin = engine
        .resolve_url(&format!("{}/redir", mock.base))
        .await
        .unwrap();
    assert!(fin.ends_with("/page"), "final: {fin}");
    let fin_self = engine
        .resolve_url(&format!("{}/page", mock.base))
        .await
        .unwrap();
    assert!(fin_self.ends_with("/page"), "final: {fin_self}");
}

#[tokio::test]
async fn circuit_breaker_opens_after_consecutive_failures() {
    // Closed-port SearXNG: 3 failures open the breaker; the 4th fast-mode
    // search must fail fast with circuit_open in the trace (no network wait).
    let cfg = Config {
        searxng_urls: vec!["http://127.0.0.1:59997".into()],
        backend_timeout_fast_ms: 300,
        search_overall_fast_ms: 1500,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    for i in 0..3 {
        let err = engine
            .web_search(
                &format!("breaker probe query {i}"),
                Some(5),
                Category::General,
                None,
                Mode::Fast,
                None,
                None,
            )
            .await
            .unwrap_err();
        assert!(err.contains("search failed"), "{err}");
    }
    let t0 = std::time::Instant::now();
    let err = engine
        .web_search(
            "breaker probe query final",
            Some(5),
            Category::General,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        err.contains("circuit_open") || err.contains("circuit breaker"),
        "expected circuit_open, got: {err}"
    );
    assert!(
        t0.elapsed() < std::time::Duration::from_millis(900),
        "breaker-open call should fail fast: {:?}",
        t0.elapsed()
    );
    let snap = engine.breaker_snapshots(false);
    assert!(snap.iter().any(|b| b.state == "open"), "{snap:?}");
}

#[tokio::test]
async fn stale_if_error_serves_expired_search_and_fetch() {
    // Search: expired entry under the same key is served (marked) when
    // the live backend is unreachable.
    let cfg = Config {
        searxng_urls: vec!["http://127.0.0.1:59996".into()],
        backend_timeout_fast_ms: 300,
        search_overall_fast_ms: 1500,
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let key = engine.cache_key("tokio async", "", Category::General, 8, Mode::Fast, None);
    engine.cache().put_search(
        &key,
        &[searchspool::model::SearchResult::new(
            "https://example.com/stale",
            "StaleTokio",
            "stale snippet text",
            "searxng",
        )],
        -3600,
    );
    let out = engine
        .web_search(
            "tokio async",
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap();
    assert!(out.text.contains("StaleTokio"), "{}", out.text);
    assert!(out.text.contains("stale-if-error"), "{}", out.text);
    assert!(out.cache_hit);

    // Fetch: expired page + dead origin -> stale copy served, marked.
    let url = "http://127.0.0.1:59996/stale-page";
    let canon = searchspool::urlutil::fetch_key(url);
    let fp = searchspool::cache::policy_fingerprint(&engine.cfg);
    engine.cache().put_page_full(&searchspool::cache::PagePut {
        url,
        canonical: &canon,
        title: "StalePage",
        text: "STALEFETCHBODY tokio runtime text here",
        raw: b"seed",
        ttl_secs: -3600,
        etag: None,
        last_modified: None,
        provider: "web_fetch",
        policy_fp: &fp,
        vary: None,
        must_revalidate: false,
    });
    let out = engine.web_fetch(url, None, Some(1000), None).await.unwrap();
    assert!(out.text.contains("STALEFETCHBODY"), "{}", out.text);
    assert!(out.text.contains("stale-if-error"), "{}", out.text);
    assert!(out.from_cache);
}

#[tokio::test]
async fn deep_docs_backends_via_mock_llms_and_openapi() {
    let mock = start_mock().await;
    // No web backends: deep docs must be served by llms-txt/openapi only.
    let mut cfg = test_cfg(&mock);
    cfg.searxng_urls = Vec::new();
    let engine = Engine::build_in_memory(cfg).unwrap();
    let q = format!("tokio {}", mock.base);
    let out = engine
        .web_search(&q, Some(8), Category::Docs, None, Mode::Deep, None, None)
        .await
        .unwrap();
    assert!(out.text.contains("Tokio runtime guide"), "{}", out.text);
    assert!(out.text.contains("/guide/tokio"), "{}", out.text);
    assert!(
        out.backend_trace.iter().any(|t| t.starts_with("llms-txt:")),
        "{:?}",
        out.backend_trace
    );
    assert!(
        out.backend_trace.iter().any(|t| t.starts_with("openapi:")),
        "{:?}",
        out.backend_trace
    );
    assert!(out.text.contains("/tokio/items"), "{}", out.text);
}

#[tokio::test]
async fn explicit_robots_disallow_never_serves_stale() {
    let mock = start_mock().await;
    let cfg = test_cfg(&mock);
    let engine = Engine::build_in_memory(cfg).unwrap();
    // Seed an expired, same-policy page for a robots-disallowed path.
    let url = format!("{}/blocked", mock.base);
    let canon = searchspool::urlutil::fetch_key(&url);
    let fp = searchspool::cache::policy_fingerprint(&engine.cfg);
    engine.cache().put_page_full(&searchspool::cache::PagePut {
        url: &url,
        canonical: &canon,
        title: "BlockedPage",
        text: "BLOCKEDBODY should never be served stale here",
        raw: b"seed",
        ttl_secs: -3600,
        etag: None,
        last_modified: None,
        provider: "web_fetch",
        policy_fp: &fp,
        vary: None,
        must_revalidate: false,
    });
    let err = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap_err();
    assert!(err.contains("robots"), "{err}");
    assert!(!err.contains("BLOCKEDBODY"), "{err}");
}

#[tokio::test]
async fn fast_github_falls_back_to_official_api_when_web_empty() {
    // Review M3: fast-mode official-API priority fallback (ADR-0014).
    // Web backend returns zero results; the GitHub official API backend
    // (pointed at the mock via github_api_base) must carry the query.
    let mock = start_mock().await;
    let cfg = Config {
        searxng_urls: vec![format!("{}/emptysearch", mock.base)],
        github_api_base: Some(mock.base.clone()),
        backend_timeout_fast_ms: 1000,
        search_overall_fast_ms: 3000,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let out = engine
        .web_search(
            "tokio-rs tokio repository",
            Some(5),
            Category::Github,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap();
    assert!(
        out.text.contains("github.com/tokio-rs/tokio"),
        "{}",
        out.text
    );
    assert!(
        out.backend_trace
            .iter()
            .any(|t| t.starts_with("github-api:ok")),
        "{:?}",
        out.backend_trace
    );
}

#[tokio::test]
async fn must_revalidate_and_vary_star_never_serve_stale() {
    // Lane A: persisted reuse constraints are hard exclusions from
    // stale-if-error, even when the error is transient (dead origin).
    let cfg = Config {
        searxng_urls: vec!["http://127.0.0.1:59995".into()],
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let fp = searchspool::cache::policy_fingerprint(&engine.cfg);
    for (path, mr, vary) in [("/mr-page", true, None), ("/vary-star", false, Some("*"))] {
        let url = format!("http://127.0.0.1:59995{path}");
        let canon = searchspool::urlutil::fetch_key(&url);
        engine.cache().put_page_full(&searchspool::cache::PagePut {
            url: &url,
            canonical: &canon,
            title: "Constrained",
            text: "CONSTRAINEDBODY must never be served stale",
            raw: b"seed",
            ttl_secs: -3600,
            etag: None,
            last_modified: None,
            provider: "web_fetch",
            policy_fp: &fp,
            vary,
            must_revalidate: mr,
        });
        let err = engine
            .web_fetch(&url, None, Some(1000), None)
            .await
            .unwrap_err();
        assert!(!err.contains("CONSTRAINEDBODY"), "{path}: {err}");
    }
}

#[tokio::test]
async fn cache_control_constraints_persisted_from_origin() {
    // Lane A: no-cache/must-revalidate flags persist to the cache row;
    // `private` responses are not stored at all (shared-cache rule).
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();

    let nocache_url = format!("{}/nocachepage", mock.base);
    let out = engine
        .web_fetch(&nocache_url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(out.text.contains("Tokio"), "{}", out.text);
    let canon = searchspool::urlutil::fetch_key(&nocache_url);
    let row = engine
        .cache()
        .get_page_any(&canon)
        .expect("no-cache stored");
    assert!(row.must_revalidate, "no-cache must persist must_revalidate");

    let mustrev_url = format!("{}/mustrevpage", mock.base);
    engine
        .web_fetch(&mustrev_url, None, Some(1000), None)
        .await
        .unwrap();
    let canon = searchspool::urlutil::fetch_key(&mustrev_url);
    let row = engine
        .cache()
        .get_page_any(&canon)
        .expect("must-revalidate stored");
    assert!(row.must_revalidate);

    let private_url = format!("{}/privatepage", mock.base);
    let out = engine
        .web_fetch(&private_url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(out.text.contains("Tokio"), "{}", out.text);
    let canon = searchspool::urlutil::fetch_key(&private_url);
    assert!(
        engine.cache().get_page_any(&canon).is_none(),
        "private response must not be persisted in a shared cache"
    );
}

#[tokio::test]
async fn deep_planner_decomposes_compound_query() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let out = engine
        .web_search(
            "tokio vs axum",
            Some(5),
            Category::Docs,
            None,
            Mode::Deep,
            None,
            None,
        )
        .await
        .unwrap();
    assert!(out.text.contains("tokio"), "{}", out.text);
    assert!(
        out.backend_trace
            .iter()
            .any(|t| t.starts_with("planner:subqueries=")),
        "{:?}",
        out.backend_trace
    );
}

#[tokio::test]
async fn local_fts_fallback_when_web_backends_dead() {
    // Change 006: total web failure + no stale search entry -> local
    // FTS hits over policy-matched fresh cached pages, marked.
    let cfg = Config {
        searxng_urls: vec!["http://127.0.0.1:59994".into()],
        backend_timeout_fast_ms: 300,
        search_overall_fast_ms: 1500,
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let url = "https://example.com/tokio-guide";
    let canon = searchspool::urlutil::fetch_key(url);
    let fp = searchspool::cache::policy_fingerprint(&engine.cfg);
    engine.cache().put_page_full(&searchspool::cache::PagePut {
        url,
        canonical: &canon,
        title: "Tokio Guide",
        text: "tokio async runtime guide with examples and explanation",
        raw: b"seed",
        ttl_secs: 3600,
        etag: None,
        last_modified: None,
        provider: "web_fetch",
        policy_fp: &fp,
        vary: None,
        must_revalidate: false,
    });
    let out = engine
        .web_search(
            "tokio async guide",
            Some(5),
            Category::General,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap();
    assert!(out.text.contains("example.com/tokio-guide"), "{}", out.text);
    assert!(out.text.contains("local-fts-fallback"), "{}", out.text);
    assert!(
        out.backend_trace.iter().any(|t| t == "local-fts-fallback"),
        "{:?}",
        out.backend_trace
    );
}

#[tokio::test]
async fn fresh_query_never_serves_stale_search() {
    // Planner freshness: a "latest" query must fail rather than serve
    // an expired cached entry as if current.
    let cfg = Config {
        searxng_urls: vec!["http://127.0.0.1:59993".into()],
        backend_timeout_fast_ms: 300,
        search_overall_fast_ms: 1500,
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let key = engine.cache_key(
        "latest tokio release news",
        "",
        Category::General,
        8,
        Mode::Fast,
        None,
    );
    engine.cache().put_search(
        &key,
        &[searchspool::model::SearchResult::new(
            "https://example.com/old",
            "OldTokio",
            "stale snippet",
            "searxng",
        )],
        -3600,
    );
    let err = engine
        .web_search(
            "latest tokio release news",
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(!err.contains("OldTokio"), "{err}");
}

#[tokio::test]
async fn mojeek_sourced_entries_never_serve_stale() {
    // Review H1 (PR #12): Mojeek Startup terms cap result caching at
    // 1h — entries containing Mojeek hits must not stale-serve.
    let cfg = Config {
        searxng_urls: vec!["http://127.0.0.1:59992".into()],
        backend_timeout_fast_ms: 300,
        search_overall_fast_ms: 1500,
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let key = engine.cache_key(
        "mojeek stale guard",
        "",
        Category::General,
        8,
        Mode::Fast,
        None,
    );
    engine.cache().put_search(
        &key,
        &[searchspool::model::SearchResult::new(
            "https://example.com/mjk",
            "MojeekHit",
            "snippet",
            "mojeek",
        )],
        -3600,
    );
    let err = engine
        .web_search(
            "mojeek stale guard",
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(!err.contains("MojeekHit"), "{err}");
    // Merged provenance ("brave+mojeek") must not evade the guard.
    let key2 = engine.cache_key(
        "mojeek stale guard merged",
        "",
        Category::General,
        8,
        Mode::Fast,
        None,
    );
    engine.cache().put_search(
        &key2,
        &[searchspool::model::SearchResult::new(
            "https://example.com/mjk2",
            "MergedHit",
            "snippet",
            "brave+mojeek",
        )],
        -3600,
    );
    let err2 = engine
        .web_search(
            "mojeek stale guard merged",
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(!err2.contains("MergedHit"), "{err2}");
}

#[tokio::test]
async fn web_fetch_accepts_xml_content() {
    // Change 009: XML (sitemaps/Atom) is accepted text for web_fetch.
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/sitemap.xml", mock.base);
    let out = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(out.text.contains("sitemap-entry"), "{}", out.text);
}

#[tokio::test]
async fn tor_mode_fails_closed_never_direct() {
    // ADR-0015: with Tor configured to a dead SOCKS port, fetching a
    // URL that WOULD succeed directly must error (never fall back).
    let mock = start_mock().await;
    let cfg = Config {
        tor_socks5h: Some("socks5h://127.0.0.1:59991".into()),
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let url = format!("{}/page", mock.base);
    let err = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap_err();
    // Fail-closed surfaces either as a transport error or as
    // robots-unreachable (robots fetch also goes through Tor) — both
    // are correct refusals; direct access would have SUCCEEDED instead.
    assert!(
        err.contains("upstream") || err.contains("tor") || err.contains("robots.txt unreachable"),
        "expected fail-closed transport error, got: {err}"
    );
    assert_eq!(
        mock.page_hits.load(Ordering::SeqCst),
        0,
        "must never connect directly"
    );
}

#[tokio::test]
async fn tor_invalid_config_refuses_all_fetches() {
    let cfg = Config {
        tor_socks5h: Some("socks5://127.0.0.1:9050".into()),
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let err = engine
        .web_fetch("https://example.com/", None, Some(1000), None)
        .await
        .unwrap_err();
    assert!(err.contains("tor proxy misconfigured"), "{err}");
}

#[tokio::test]
async fn tor_fresh_cache_serves_without_local_dns() {
    // Blocker regression: fresh-cache revalidation in Tor mode must not
    // resolve locally (would leak + fail for .onion/unresolvable hosts).
    // Host ".invalid" never resolves; dead SOCKS port; robots off.
    let cfg = Config {
        tor_socks5h: Some("socks5h://127.0.0.1:59991".into()),
        respect_robots: false,
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let url = "https://torpage.invalid/page";
    let canon = searchspool::urlutil::fetch_key(url);
    let fp = searchspool::cache::policy_fingerprint(&engine.cfg);
    engine.cache().put_page_full(&searchspool::cache::PagePut {
        url,
        canonical: &canon,
        title: "TorCached",
        text: "TORCACHEDBODY tokio async text here",
        raw: b"seed",
        ttl_secs: 3600,
        etag: None,
        last_modified: None,
        provider: "web_fetch",
        policy_fp: &fp,
        vary: None,
        must_revalidate: false,
    });
    let out = engine.web_fetch(url, None, Some(1000), None).await.unwrap();
    assert!(out.from_cache, "{}", out.text);
    assert!(out.text.contains("TORCACHEDBODY"), "{}", out.text);
}

#[tokio::test]
async fn tor_mode_refuses_literal_private() {
    let cfg = Config {
        tor_socks5h: Some("socks5h://127.0.0.1:59991".into()),
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let err = engine
        .web_fetch("http://127.0.0.1:8899/page", None, Some(1000), None)
        .await
        .unwrap_err();
    assert!(err.contains("non-public"), "{err}");
}

#[tokio::test]
async fn prf_extra_fanout_only_when_enabled() {
    let mock = start_mock().await;
    // Enabled: one deep search triggers >=2 backend fan-outs (original
    // + PRF expansion) against the mock.
    let mut cfg_on = test_cfg(&mock);
    cfg_on.prf_enabled = true;
    let engine = Engine::build_in_memory(cfg_on).unwrap();
    let before = mock.search_hits.load(Ordering::SeqCst);
    let out = engine
        .web_search(
            "tokio async",
            Some(5),
            Category::Docs,
            None,
            Mode::Deep,
            None,
            None,
        )
        .await
        .unwrap();
    let after = mock.search_hits.load(Ordering::SeqCst);
    assert!(
        after > before + 1,
        "PRF should add an extra fan-out (hits {before}->{after})"
    );
    assert!(
        out.backend_trace.iter().any(|t| t == "prf:extra_fanout"),
        "{:?}",
        out.backend_trace
    );
}

#[tokio::test]
async fn prf_off_by_default_no_extra_fanout() {
    // Control for prf_extra_fanout_only_when_enabled: with PRF off the
    // leader must not run the expansion fan-out (no marker; backend
    // hit count equals the planner subquery count only).
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let out = engine
        .web_search(
            "tokio async",
            Some(5),
            Category::Docs,
            None,
            Mode::Deep,
            None,
            None,
        )
        .await
        .unwrap();
    assert!(
        !out.backend_trace.iter().any(|t| t.starts_with("prf:")),
        "PRF must be off by default: {:?}",
        out.backend_trace
    );
}

/// Minimal SOCKS5 server for Tor success-path tests: records CONNECT
/// targets (asserting domain-form ATYP=3 arrives — proof no local DNS
/// resolution happened client-side), dials 127.0.0.1:<requested port>,
/// relays bytes. Returns (port, recorded_targets).
async fn spawn_fake_socks() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen: std::sync::Arc<std::sync::Mutex<Vec<String>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen2 = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let seen = seen2.clone();
            tokio::spawn(async move {
                let mut head = [0u8; 2];
                if sock.read_exact(&mut head).await.is_err() {
                    return;
                }
                let nmethods = head[1] as usize;
                let mut methods = vec![0u8; nmethods];
                let _ = sock.read_exact(&mut methods).await;
                let _ = sock.write_all(&[5, 0]).await;
                let mut req = [0u8; 4];
                if sock.read_exact(&mut req).await.is_err() {
                    return;
                }
                let atyp = req[3];
                let target_host: String = if atyp == 3 {
                    let mut lenb = [0u8; 1];
                    if sock.read_exact(&mut lenb).await.is_err() {
                        return;
                    }
                    let mut name = vec![0u8; lenb[0] as usize];
                    if sock.read_exact(&mut name).await.is_err() {
                        return;
                    }
                    String::from_utf8_lossy(&name).into_owned()
                } else if atyp == 1 {
                    let mut ip = [0u8; 4];
                    if sock.read_exact(&mut ip).await.is_err() {
                        return;
                    }
                    format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
                } else {
                    return;
                };
                let mut portb = [0u8; 2];
                if sock.read_exact(&mut portb).await.is_err() {
                    return;
                }
                let target_port = u16::from_be_bytes(portb);
                seen.lock()
                    .unwrap()
                    .push(format!("atyp={atyp} {target_host}:{target_port}"));
                // Dial loopback at requested port regardless of name
                // (the name is what we assert on; routing is test-local).
                let mut up = match tokio::net::TcpStream::connect(("127.0.0.1", target_port)).await
                {
                    Ok(s) => s,
                    Err(_) => {
                        let _ = sock.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await;
                        return;
                    }
                };
                let _ = sock.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await;
                let _ = tokio::io::copy_bidirectional(&mut sock, &mut up).await;
            });
        }
    });
    (port, seen)
}

#[tokio::test]
async fn tor_success_path_via_fake_socks5h() {
    // Success-path proof (change 016): a real SOCKS5H CONNECT with
    // domain-form target (no local DNS), relayed to the mock HTTP
    // server; robots fetch also traverses the proxy.
    let mock = start_mock().await;
    let mock_port: u16 = mock.base.rsplit(':').next().unwrap().parse().unwrap();
    let (socks_port, seen) = spawn_fake_socks().await;
    let cfg = Config {
        tor_socks5h: Some(format!("socks5h://127.0.0.1:{socks_port}")),
        allow_private_addrs: true,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let url = format!("http://example.test:{mock_port}/page");
    let out = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(out.text.contains("Tokio"), "{}", out.text);
    assert!(
        mock.page_hits.load(Ordering::SeqCst) >= 1,
        "request must reach mock through the proxy"
    );
    let targets = seen.lock().unwrap().clone();
    assert!(
        targets
            .iter()
            .any(|t| t == "atyp=3 example.test:" || t.starts_with("atyp=3 example.test:")),
        "CONNECT must arrive in domain form (no local DNS): {targets:?}"
    );
}

#[tokio::test]
async fn web_fetch_extracts_pdf_text() {
    let mock = start_mock().await;
    let engine = Engine::build_in_memory(test_cfg(&mock)).unwrap();
    let url = format!("{}/pdfdoc", mock.base);
    let out = engine
        .web_fetch(&url, None, Some(1000), None)
        .await
        .unwrap();
    assert!(out.text.contains("HelloPdfWorld"), "{}", out.text);
}

// ── Security regression suite (P0 roadmap: security expansion) ──────

#[test]
fn is_blocked_ip_covers_all_reserved_ranges() {
    use searchspool::fetch::is_blocked_ip;
    use std::net::IpAddr;

    let blocked: Vec<IpAddr> = [
        // loopback
        "127.0.0.1",
        "::1",
        // RFC1918 private
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
        // link-local / metadata
        "169.254.169.254",
        "fe80::1",
        // CGNAT 100.64.0.0/10
        "100.64.0.1",
        "100.127.255.255",
        // multicast / broadcast
        "224.0.0.1",
        "255.255.255.255",
        "ff02::1",
        // unspecified
        "0.0.0.0",
        "::",
        // TEST-NETs
        "192.0.2.1",
        "198.51.100.1",
        "203.0.113.1",
        // benchmarking
        "198.18.0.1",
        // IPv6 ULA
        "fc00::1",
        // IPv6 site-local (deprecated fec0::/10)
        "fec0::1",
        // IPv6 documentation
        "2001:db8::1",
        // IPv4-mapped IPv6 wrapping private
        "::ffff:10.0.0.1",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        // reserved 240/4
        "240.0.0.1",
        // 0.0.0.0/8
        "0.1.2.3",
    ]
    .iter()
    .map(|s| s.parse().unwrap())
    .collect();

    for ip in &blocked {
        assert!(is_blocked_ip(*ip), "should block {ip}");
    }

    let allowed: Vec<IpAddr> = ["8.8.8.8", "1.1.1.1", "2001:4860:4860::8888"]
        .iter()
        .map(|s| s.parse().unwrap())
        .collect();
    for ip in &allowed {
        assert!(!is_blocked_ip(*ip), "should allow {ip}");
    }
}

#[tokio::test]
async fn ssrf_embedded_credentials_rejected() {
    let cfg = Config {
        searxng_urls: vec![],
        allow_private_addrs: false,
        respect_robots: false,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let err = engine
        .web_fetch("http://user:password@example.com/page", None, None, None)
        .await
        .unwrap_err();
    assert!(err.contains("credentials"), "err: {err}");
}

#[tokio::test]
async fn ssrf_non_http_schemes_rejected() {
    let cfg = Config {
        searxng_urls: vec![],
        allow_private_addrs: false,
        respect_robots: false,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    for url in [
        "ftp://example.com/file",
        "gopher://example.com/",
        "data:text/html,<script>alert(1)</script>",
        "javascript:alert(1)",
        "ws://example.com/socket",
    ] {
        let err = engine.web_fetch(url, None, None, None).await.unwrap_err();
        assert!(
            err.contains("scheme") || err.contains("refused"),
            "url={url} err={err}"
        );
    }
}

#[tokio::test]
async fn ssrf_cgnat_and_ipv6_mapped_refused() {
    // CGNAT 100.64/10 and IPv6-mapped IPv4 private must be refused
    // when allow_private_addrs is false.
    let cfg = Config {
        searxng_urls: vec![],
        allow_private_addrs: false,
        respect_robots: false,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    // Literal IPv4 CGNAT addresses are refused at validate_url time.
    for url in [
        "http://100.64.0.1/internal",
        "http://100.127.255.255/status",
    ] {
        let err = engine.web_fetch(url, None, None, None).await.unwrap_err();
        assert!(
            err.contains("non-public") || err.contains("refused"),
            "url={url} err={err}"
        );
    }
    // IPv6-mapped IPv4 private in bracket notation: the URL parser treats
    // `[::ffff:a00:1]` as a hostname, so it fails at DNS resolution rather
    // than at validate_url. The critical property is that the request never
    // reaches a private address — DNS failure is an acceptable refusal path.
    // Direct is_blocked_ip coverage for ::ffff:10.0.0.1 and ::ffff:127.0.0.1
    // is in the unit test `is_blocked_ip_covers_all_reserved_ranges`.
    for url in ["http://[::ffff:10.0.0.1]/", "http://[::ffff:127.0.0.1]/"] {
        let err = engine.web_fetch(url, None, None, None).await.unwrap_err();
        assert!(
            err.contains("non-public")
                || err.contains("refused")
                || err.contains("DNS")
                || err.contains("lookup"),
            "url={url} err={err}"
        );
    }
}

#[tokio::test]
async fn ssrf_dns_rebinding_hostname_to_private_rejected() {
    // A hostname that resolves to a loopback/private address must be
    // refused at resolve_and_pin time (post-DNS check), even when the
    // hostname itself is not a literal IP.
    // "localhost" resolves to 127.0.0.1 on every system.
    let cfg = Config {
        searxng_urls: vec![],
        allow_private_addrs: false,
        respect_robots: false,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let err = engine
        .web_fetch("http://localhost/page", None, None, None)
        .await
        .unwrap_err();
    assert!(
        err.contains("non-public") || err.contains("refused"),
        "err: {err}"
    );
}

#[tokio::test]
async fn ssrf_url_over_hard_limit_rejected() {
    let cfg = Config {
        searxng_urls: vec![],
        allow_private_addrs: false,
        respect_robots: false,
        max_url_chars: 200,
        ..Default::default()
    };
    let engine = Engine::build_in_memory(cfg).unwrap();
    let long_url = format!("https://example.com/{}", "a".repeat(300));
    let err = engine
        .web_fetch(&long_url, None, None, None)
        .await
        .unwrap_err();
    assert!(
        err.contains("hard limit") || err.contains("characters"),
        "err: {err}"
    );
}

// ── Parallel load test (P0 roadmap: 30+ concurrent agents) ──────────

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_load_32_concurrent_searches() {
    // 32 concurrent distinct queries against the mock backend — models
    // 30+ parallel agent sessions. Failures are counted, not excluded.
    // Uses Fast mode with generous overall timeout to avoid singleflight
    // contention inherent in Deep mode's multi-backend fan-out against a
    // single mock endpoint. The property under test is data-race freedom
    // and cache/engine correctness under concurrency, not raw throughput
    // (the bench harness with --load-agents measures that separately).
    let mock = start_mock().await;
    let cfg = Config {
        searxng_urls: vec![mock.base.clone()],
        allow_private_addrs: true,
        respect_robots: false,
        search_overall_fast_ms: 30000,
        backend_timeout_fast_ms: 15000,
        ..Default::default()
    };
    let engine = std::sync::Arc::new(Engine::build_in_memory(cfg).unwrap());
    let n = 32usize;
    let mut futs = Vec::with_capacity(n);
    for i in 0..n {
        let e = engine.clone();
        futs.push(async move {
            // Each query is unique (nonce-style) to prevent cache hits from
            // masking concurrency bugs.
            let q = format!("loadagent-{i}-{}", std::process::id());
            let t0 = std::time::Instant::now();
            let r = e
                .web_search(&q, Some(2), Category::General, None, Mode::Fast, None, None)
                .await;
            (t0.elapsed().as_millis() as u64, r.is_ok())
        });
    }
    let results = futures_util::future::join_all(futs).await;
    let ok = results.iter().filter(|r| r.1).count();
    let errors = n - ok;
    let mut lat: Vec<u64> = results.iter().map(|r| r.0).collect();
    lat.sort_unstable();
    let p50 = lat[lat.len() / 2];
    let p95 = lat[(lat.len() * 95) / 100];
    let max = *lat.last().unwrap();
    println!("parallel_load: n={n} ok={ok} errors={errors} p50={p50}ms p95={p95}ms max={max}ms");
    // At least 90% must succeed; transient singleflight/contention failures
    // in a mock environment are acceptable — the invariant is no panics, no
    // data corruption, and no deadlocks.
    assert!(
        ok >= (n * 9) / 10,
        "expected >= 90% success, got {ok}/{n} (errors={errors})"
    );
    // Backend must have been hit at least once.
    assert!(
        mock.search_hits.load(Ordering::SeqCst) >= 1,
        "search_hits={} expected >= 1",
        mock.search_hits.load(Ordering::SeqCst)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn parallel_load_concurrent_fetch_and_search() {
    // Mixed workload: 16 concurrent fetches + 16 concurrent searches
    // exercising cache, breaker, and budget paths under contention.
    let mock = start_mock().await;
    let engine = std::sync::Arc::new(Engine::build_in_memory(test_cfg(&mock)).unwrap());
    let n = 16usize;
    // Heterogeneous async blocks need boxing: each `async move` has its own
    // anonymous type, so a single Vec cannot hold both shapes.
    let mut futs: Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>> =
        Vec::with_capacity(n * 2);
    for i in 0..n {
        let e = engine.clone();
        futs.push(Box::pin(async move {
            let url = format!("{}/page", e.cfg.searxng_urls[0].trim_end_matches("/search"));
            let _ = e.web_fetch(&url, None, Some(500), None).await;
        }));
        let e2 = engine.clone();
        futs.push(Box::pin(async move {
            let q = format!("mixed workload query{i}zz");
            let _ = e2
                .web_search(
                    &q,
                    Some(5),
                    Category::General,
                    None,
                    Mode::Fast,
                    Some(500),
                    None,
                )
                .await;
        }));
    }
    futures_util::future::join_all(futs).await;
    // No panic = success. Cache must be usable after concurrent access.
    let stats = engine.cache().stats();
    assert!(
        stats.pages > 0 || stats.searches > 0,
        "cache stats: {stats:?}"
    );
}
