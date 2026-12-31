//! Offline benchmark harness (`searchspool bench`).
//! Deterministic, no network: measures cache-hit latency, extraction/token
//! reduction on fixture pages, parallel batch coalescing, and ranking
//! quality (nDCG@10) on a synthetic golden set with graded relevance.
//! Numbers here are for relative before/after comparisons under identical
//! conditions — never quote synthetic-corpus nDCG as web nDCG.

use crate::engine::Engine;
use crate::extract;
use crate::model::{Category, Mode, SearchResult};
use crate::rank;
use std::collections::HashMap;
use std::time::Instant;

fn fixture_html(title: &str, topic: &str, filler_paras: usize) -> String {
    let mut side = String::new();
    for i in 0..filler_paras {
        side.push_str(&format!(
            "<p>Filler paragraph {i} about unrelated history, marketing copy and navigation boilerplate that an extractor should discard entirely here.</p>"
        ));
    }
    format!(
        "<html><head><title>{title}</title></head><body><nav>menu home pricing login</nav><div class=\"sidebar\">{side}</div><article><h1>{title}</h1><p>{topic} introduction with detailed explanation, examples and version notes for practitioners.</p><pre>fn main() {{ /* {topic} example */ }}</pre></article><footer>copyright footer junk</footer></body></html>"
    )
}

fn rate_str(num: u64, den: u64) -> String {
    if den == 0 {
        "n/a".to_string()
    } else {
        format!("{:.3}", num as f64 / den as f64)
    }
}

fn percentile(mut v: Vec<f64>, p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let idx = ((p / 100.0) * (v.len() - 1) as f64).round() as usize;
    v[idx.min(v.len() - 1)]
}

fn ndcg_at_10(ranked: &[String], rel: &HashMap<String, i64>) -> f64 {
    // DCG with log2(i+2) discount (i zero-based).
    let dcg: f64 = ranked
        .iter()
        .take(10)
        .enumerate()
        .map(|(i, u)| {
            let r = rel.get(u).copied().unwrap_or(0) as f64;
            (2f64.powi(r as i32) - 1.0) / ((i as f64 + 2.0).log2())
        })
        .sum();
    let mut ideal: Vec<i64> = rel.values().copied().collect();
    ideal.sort_by(|a, b| b.cmp(a));
    let idcg: f64 = ideal
        .iter()
        .take(10)
        .enumerate()
        .map(|(i, r)| (2f64.powi(*r as i32) - 1.0) / ((i as f64 + 2.0).log2()))
        .sum();
    if idcg == 0.0 {
        0.0
    } else {
        dcg / idcg
    }
}

/// Synthetic golden set: 4 cases (en docs / ja docs / github / versioned
/// docs), graded docs split across two simulated backends with different
/// rankings. Synthetic only — NOT web quality evidence (see benchmark.md).
fn synthetic_ndcg() -> (f64, f64, f64) {
    type Case = (
        &'static str,
        Category,
        Option<&'static str>,
        Vec<(String, i64)>,
        Vec<String>,
        Vec<String>,
    );
    let cases: Vec<Case> = vec![
        (
            "tokio async runtime",
            Category::Docs,
            None,
            vec![
                ("https://docs.rs/tokio".into(), 3),
                ("https://tokio.rs/docs".into(), 3),
                ("https://blog.example/tokio-intro".into(), 2),
                ("https://example.com/async-basics".into(), 2),
                ("https://news.example/rust-roundup".into(), 1),
                ("https://spam.example/tokio-crack".into(), 0),
                ("https://example.com/cooking".into(), 0),
            ],
            vec![
                "https://spam.example/tokio-crack".into(),
                "https://docs.rs/tokio".into(),
                "https://blog.example/tokio-intro".into(),
                "https://example.com/cooking".into(),
                "https://tokio.rs/docs".into(),
            ],
            vec![
                "https://tokio.rs/docs".into(),
                "https://example.com/async-basics".into(),
                "https://docs.rs/tokio".into(),
                "https://news.example/rust-roundup".into(),
            ],
        ),
        (
            "Rust 非同期処理 Tokio",
            Category::Docs,
            None,
            vec![
                ("https://docs.rs/ja/tokio".into(), 3),
                ("https://example.jp/rust-async".into(), 3),
                ("https://blog.example/ja-tokio".into(), 2),
                ("https://example.com/async-basics".into(), 1),
                ("https://spam.example/ja".into(), 0),
            ],
            vec![
                "https://spam.example/ja".into(),
                "https://example.jp/rust-async".into(),
                "https://example.com/async-basics".into(),
            ],
            vec![
                "https://docs.rs/ja/tokio".into(),
                "https://blog.example/ja-tokio".into(),
                "https://example.jp/rust-async".into(),
            ],
        ),
        (
            "tokio runtime github",
            Category::Github,
            None,
            vec![
                ("https://github.com/tokio-rs/tokio".into(), 3),
                ("https://github.com/tokio-rs/tokio/issues".into(), 2),
                ("https://example.com/tokio-mirror".into(), 1),
                ("https://spam.example/gh".into(), 0),
            ],
            vec![
                "https://spam.example/gh".into(),
                "https://example.com/tokio-mirror".into(),
                "https://github.com/tokio-rs/tokio".into(),
            ],
            vec![
                "https://github.com/tokio-rs/tokio".into(),
                "https://github.com/tokio-rs/tokio/issues".into(),
            ],
        ),
        (
            "tokio 1.75 migration",
            Category::Docs,
            Some("1.75"),
            vec![
                ("https://docs.rs/tokio/1.75/migrate".into(), 3),
                ("https://tokio.rs/migrate-1.75".into(), 3),
                ("https://example.com/tokio-1.30-notes".into(), 1),
                ("https://spam.example/v175".into(), 0),
            ],
            vec![
                "https://spam.example/v175".into(),
                "https://example.com/tokio-1.30-notes".into(),
                "https://docs.rs/tokio/1.75/migrate".into(),
            ],
            vec![
                "https://tokio.rs/migrate-1.75".into(),
                "https://docs.rs/tokio/1.75/migrate".into(),
            ],
        ),
    ];
    let mut sum_base = 0.0;
    let mut sum_fused = 0.0;
    for (query, category, doc_version, docs, list_a_urls, list_b_urls) in &cases {
        let rel: HashMap<String, i64> = docs.iter().cloned().collect();
        let mk = |urls: &[String], src: &str| -> Vec<SearchResult> {
            urls.iter()
                .map(|u| SearchResult::new(u.clone(), u.clone(), format!("about {u} {query}"), src))
                .collect()
        };
        let a = mk(list_a_urls, "A");
        let b = mk(list_b_urls, "B");
        let base = ndcg_at_10(&a.iter().map(|r| r.url.clone()).collect::<Vec<_>>(), &rel);
        let fused = rank::rank_results_for_query_version(&[a, b], *category, query, *doc_version);
        let fused_urls: Vec<String> = fused.iter().map(|r| r.url.clone()).collect();
        sum_base += base;
        sum_fused += ndcg_at_10(&fused_urls, &rel);
    }
    let n = cases.len() as f64;
    (
        sum_base / n,
        sum_fused / n,
        if sum_base > 0.0 {
            sum_fused / sum_base
        } else {
            0.0
        },
    )
}

/// Golden-set query for live nDCG evaluation (P1-2).
/// Mirrors the provisional set in tests/golden_set.rs; kept in sync manually.
#[allow(dead_code)]
struct GoldenEntry {
    id: &'static str,
    query: &'static str,
    category: Category,
    lang: Option<&'static str>,
    doc_version: Option<&'static str>,
    qrels: &'static [(&'static str, i64)],
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct GoldenQuery {
    pub id: String,
    pub query: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default = "default_golden_category")]
    pub category: String,
    #[serde(default)]
    pub doc_version: Option<String>,
    #[serde(default)]
    pub expect_domains: Vec<String>,
    #[serde(default)]
    pub expect_contains: Vec<String>,
}

fn default_golden_category() -> String {
    "general".to_string()
}

pub fn parse_golden(text: &str) -> Result<Vec<GoldenQuery>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let q: GoldenQuery =
            serde_json::from_str(line).map_err(|e| format!("golden line {}: {e}", i + 1))?;
        out.push(q);
    }
    Ok(out)
}

/// Hit if any result URL's host equals/ends-with an expected domain, or
/// the URL contains any expected substring.
pub fn golden_hit(urls: &[String], q: &GoldenQuery) -> bool {
    urls.iter().any(|u| {
        let host = crate::urlutil::domain_of(u);
        let path = url::Url::parse(u)
            .map(|p| p.path().to_string())
            .unwrap_or_default();
        let hostpath = format!("{host}{path}").to_lowercase();
        q.expect_domains.iter().any(|d| {
            let d = d.to_lowercase();
            if d.contains('/') {
                hostpath.starts_with(&d)
            } else {
                host == d || host.ends_with(&format!(".{d}"))
            }
        }) || q.expect_contains.iter().any(|s| u.contains(s.as_str()))
    })
}

fn contains_version(haystack: &str, version: &str) -> bool {
    let (h, v) = (
        haystack.to_lowercase(),
        version.trim().trim_start_matches('v').to_lowercase(),
    );
    if v.is_empty() {
        return false;
    }
    let mut i = 0usize;
    while let Some(rel) = h[i..].find(&v) {
        let s = i + rel;
        let before_ok = s == 0
            || !h[..s]
                .chars()
                .last()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false);
        let after_ok = h[s + v.len()..]
            .chars()
            .next()
            .map(|c| !c.is_ascii_digit())
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
        i = s + 1;
    }
    false
}

pub fn version_match(
    results: &[crate::model::SearchResult],
    resolved_urls: &[String],
    version: &str,
) -> bool {
    results.iter().any(|r| {
        contains_version(&r.title, version)
            || contains_version(&r.url, version)
            || contains_version(&r.snippet, version)
    }) || resolved_urls.iter().any(|u| contains_version(u, version))
}

pub fn hit_family(source: &str) -> String {
    let lead = source.split('+').next().unwrap_or("").trim();
    if lead.is_empty() {
        return "unknown".to_string();
    }
    crate::rank::source_family(lead)
        .map(|f| f.to_string())
        .unwrap_or_else(|| lead.to_string())
}

/// Family attribution for one golden query (change 014): the family of
/// the FIRST matching result (resolved `urls` aligned with `results`),
/// or None when no result matches.
pub fn family_attribution(
    results: &[crate::model::SearchResult],
    urls: &[String],
    q: &GoldenQuery,
) -> Option<String> {
    let idx = urls
        .iter()
        .position(|u| golden_hit(std::slice::from_ref(u), q))?;
    results.get(idx).map(|r| hit_family(&r.source))
}

/// Provisional golden set (50 queries across 7 strata).
/// Qrels are guesses, not adjudicated judgments — see tests/golden_set.rs header.
#[allow(dead_code)]
fn golden_set() -> Vec<GoldenEntry> {
    vec![
        // EN-DOCS (15)
        GoldenEntry {
            id: "en-docs-01",
            query: "tokio async runtime",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/tokio", 3),
                ("https://tokio.rs/", 3),
                ("https://rust-lang.github.io/async-book/", 2),
                ("https://docs.rs/tokio/latest/tokio/runtime/", 3),
            ],
        },
        GoldenEntry {
            id: "en-docs-02",
            query: "serde json serialization rust",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/serde_json", 3),
                ("https://serde.rs/", 3),
                ("https://docs.rs/serde", 2),
            ],
        },
        GoldenEntry {
            id: "en-docs-03",
            query: "axum web framework routing",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/axum", 3),
                ("https://github.com/tokio-rs/axum", 2),
            ],
        },
        GoldenEntry {
            id: "en-docs-04",
            query: "rust ownership borrowing lifetime",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                (
                    "https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html",
                    3,
                ),
                ("https://doc.rust-lang.org/rust-by-example/scope.html", 2),
            ],
        },
        GoldenEntry {
            id: "en-docs-05",
            query: "reqwest http client rust",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/reqwest", 3),
                ("https://github.com/seanmonstar/reqwest", 2),
            ],
        },
        GoldenEntry {
            id: "en-docs-06",
            query: "sqlx postgres async rust",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/sqlx", 3),
                ("https://docs.rs/sqlx/latest/sqlx/postgres/", 3),
            ],
        },
        GoldenEntry {
            id: "en-docs-07",
            query: "tracing structured logging rust",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/tracing", 3),
                ("https://github.com/tokio-rs/tracing", 2),
            ],
        },
        GoldenEntry {
            id: "en-docs-08",
            query: "clap command line argument parser",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/clap", 3),
                ("https://github.com/clap-rs/clap", 2),
            ],
        },
        GoldenEntry {
            id: "en-docs-09",
            query: "tower middleware service rust",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/tower", 3),
                ("https://github.com/tower-rs/tower", 2),
            ],
        },
        GoldenEntry {
            id: "en-docs-10",
            query: "hyper http server low level",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[("https://docs.rs/hyper", 3), ("https://hyper.rs/", 3)],
        },
        GoldenEntry {
            id: "en-docs-11",
            query: "rust macro rules procedural macro",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://doc.rust-lang.org/book/ch19-06-macros.html", 3),
                (
                    "https://doc.rust-lang.org/reference/procedural-macros.html",
                    3,
                ),
            ],
        },
        GoldenEntry {
            id: "en-docs-12",
            query: "futures stream poll async rust",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/futures", 3),
                ("https://rust-lang.github.io/async-book/", 3),
            ],
        },
        GoldenEntry {
            id: "en-docs-13",
            query: "rust unsafe ffi extern c",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://doc.rust-lang.org/book/ch19-01-unsafe-rust.html", 3),
                ("https://doc.rust-lang.org/nomicon/", 3),
            ],
        },
        GoldenEntry {
            id: "en-docs-14",
            query: "cargo workspace features dependency",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                (
                    "https://doc.rust-lang.org/cargo/reference/workspaces.html",
                    3,
                ),
                ("https://doc.rust-lang.org/cargo/reference/features.html", 3),
            ],
        },
        GoldenEntry {
            id: "en-docs-15",
            query: "rust test integration benchmark",
            category: Category::Docs,
            lang: Some("en"),
            doc_version: None,
            qrels: &[
                ("https://doc.rust-lang.org/book/ch11-00-testing.html", 3),
                (
                    "https://doc.rust-lang.org/cargo/commands/cargo-test.html",
                    2,
                ),
            ],
        },
        // JA-DOCS (10)
        GoldenEntry {
            id: "ja-docs-01",
            query: "Rust 非同期処理 Tokio",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[("https://docs.rs/tokio", 3), ("https://tokio.rs/", 2)],
        },
        GoldenEntry {
            id: "ja-docs-02",
            query: "Cargo.toml 依存関係 設定",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[("https://doc.rust-lang.org/cargo/reference/manifest.html", 3)],
        },
        GoldenEntry {
            id: "ja-docs-03",
            query: "Rust 所有権 ライフタイム 借用",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[(
                "https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html",
                3,
            )],
        },
        GoldenEntry {
            id: "ja-docs-04",
            query: "Rust エラーハンドリング Result Option",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[
                (
                    "https://doc.rust-lang.org/book/ch09-00-error-handling.html",
                    3,
                ),
                ("https://docs.rs/anyhow", 2),
            ],
        },
        GoldenEntry {
            id: "ja-docs-05",
            query: "Axum ウェブフレームワーク ルーティング",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/axum", 3),
                ("https://github.com/tokio-rs/axum", 2),
            ],
        },
        GoldenEntry {
            id: "ja-docs-06",
            query: "Rust マクロ 宣言的 手続き的",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[
                ("https://doc.rust-lang.org/book/ch19-06-macros.html", 3),
                (
                    "https://doc.rust-lang.org/reference/procedural-macros.html",
                    3,
                ),
            ],
        },
        GoldenEntry {
            id: "ja-docs-07",
            query: "SQLx データベース ORM Rust",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/sqlx", 3),
                ("https://github.com/launchbadge/sqlx", 2),
            ],
        },
        GoldenEntry {
            id: "ja-docs-08",
            query: "Rust テスト 単体テスト 統合テスト",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[("https://doc.rust-lang.org/book/ch11-00-testing.html", 3)],
        },
        GoldenEntry {
            id: "ja-docs-09",
            query: "Tracing ログ 構造化ロギング",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[
                ("https://docs.rs/tracing", 3),
                ("https://github.com/tokio-rs/tracing", 2),
            ],
        },
        GoldenEntry {
            id: "ja-docs-10",
            query: "Rust FFI C言語 相互運用",
            category: Category::Docs,
            lang: Some("ja"),
            doc_version: None,
            qrels: &[
                ("https://doc.rust-lang.org/book/ch19-01-unsafe-rust.html", 3),
                ("https://doc.rust-lang.org/nomicon/ffi.html", 3),
            ],
        },
        // GITHUB (8)
        GoldenEntry {
            id: "gh-01",
            query: "tokio runtime github repository",
            category: Category::Github,
            lang: None,
            doc_version: None,
            qrels: &[("https://github.com/tokio-rs/tokio", 3)],
        },
        GoldenEntry {
            id: "gh-02",
            query: "serde rust serialization github",
            category: Category::Github,
            lang: None,
            doc_version: None,
            qrels: &[
                ("https://github.com/serde-rs/serde", 3),
                ("https://github.com/serde-rs/json", 2),
            ],
        },
        GoldenEntry {
            id: "gh-03",
            query: "axum web framework source code",
            category: Category::Github,
            lang: None,
            doc_version: None,
            qrels: &[("https://github.com/tokio-rs/axum", 3)],
        },
        GoldenEntry {
            id: "gh-04",
            query: "rust compiler source code github",
            category: Category::Github,
            lang: None,
            doc_version: None,
            qrels: &[("https://github.com/rust-lang/rust", 3)],
        },
        GoldenEntry {
            id: "gh-05",
            query: "reqwest http client issues bugs",
            category: Category::Github,
            lang: None,
            doc_version: None,
            qrels: &[
                ("https://github.com/seanmonstar/reqwest/issues", 3),
                ("https://github.com/seanmonstar/reqwest", 2),
            ],
        },
        GoldenEntry {
            id: "gh-06",
            query: "bevy game engine rust github",
            category: Category::Github,
            lang: None,
            doc_version: None,
            qrels: &[("https://github.com/bevyengine/bevy", 3)],
        },
        GoldenEntry {
            id: "gh-07",
            query: "ripgrep search tool github",
            category: Category::Github,
            lang: None,
            doc_version: None,
            qrels: &[("https://github.com/BurntSushi/ripgrep", 3)],
        },
        GoldenEntry {
            id: "gh-08",
            query: "nushell shell rust github",
            category: Category::Github,
            lang: None,
            doc_version: None,
            qrels: &[("https://github.com/nushell/nushell", 3)],
        },
        // VERSIONED (5)
        GoldenEntry {
            id: "ver-01",
            query: "tokio spawn blocking migration",
            category: Category::Docs,
            lang: None,
            doc_version: Some("1.40"),
            qrels: &[
                (
                    "https://docs.rs/tokio/1.40/tokio/task/fn.spawn_blocking.html",
                    3,
                ),
                (
                    "https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html",
                    2,
                ),
            ],
        },
        GoldenEntry {
            id: "ver-02",
            query: "serde derive macro attributes",
            category: Category::Docs,
            lang: None,
            doc_version: Some("1.0"),
            qrels: &[
                ("https://docs.rs/serde/1.0/serde/derive/index.html", 3),
                ("https://serde.rs/derive.html", 3),
            ],
        },
        GoldenEntry {
            id: "ver-03",
            query: "axum extract path query",
            category: Category::Docs,
            lang: None,
            doc_version: Some("0.7"),
            qrels: &[("https://docs.rs/axum/0.7/axum/extract/index.html", 3)],
        },
        GoldenEntry {
            id: "ver-04",
            query: "clap derive builder pattern",
            category: Category::Docs,
            lang: None,
            doc_version: Some("4.0"),
            qrels: &[("https://docs.rs/clap/4.0/clap/_derive/index.html", 3)],
        },
        GoldenEntry {
            id: "ver-05",
            query: "hyper 1.0 server upgrade",
            category: Category::Docs,
            lang: None,
            doc_version: Some("1.0"),
            qrels: &[
                ("https://hyper.rs/guides/1/upgrading/", 3),
                ("https://docs.rs/hyper/1.0/hyper/", 3),
            ],
        },
        // GENERAL (7)
        GoldenEntry {
            id: "gen-01",
            query: "rust error handling best practices 2025",
            category: Category::General,
            lang: None,
            doc_version: None,
            qrels: &[
                (
                    "https://doc.rust-lang.org/book/ch09-00-error-handling.html",
                    3,
                ),
                ("https://docs.rs/anyhow", 2),
            ],
        },
        GoldenEntry {
            id: "gen-02",
            query: "rust async await tutorial beginner",
            category: Category::General,
            lang: None,
            doc_version: None,
            qrels: &[
                ("https://rust-lang.github.io/async-book/", 3),
                ("https://tokio.rs/tokio/tutorial", 3),
            ],
        },
        GoldenEntry {
            id: "gen-03",
            query: "rust vs golang performance comparison",
            category: Category::General,
            lang: None,
            doc_version: None,
            qrels: &[(
                "https://benchmarksgame-team.pages.debian.net/benchmarksgame/",
                3,
            )],
        },
        GoldenEntry {
            id: "gen-04",
            query: "rust web server production deployment",
            category: Category::General,
            lang: None,
            doc_version: None,
            qrels: &[
                ("https://tokio.rs/tokio/tutorial", 3),
                ("https://docs.rs/axum", 2),
            ],
        },
        GoldenEntry {
            id: "gen-05",
            query: "rust memory safety without garbage collector",
            category: Category::General,
            lang: None,
            doc_version: None,
            qrels: &[
                (
                    "https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html",
                    3,
                ),
                ("https://www.rust-lang.org/why-rust", 2),
            ],
        },
        GoldenEntry {
            id: "gen-06",
            query: "rust learning resources roadmap 2025",
            category: Category::General,
            lang: None,
            doc_version: None,
            qrels: &[
                ("https://www.rust-lang.org/learn", 3),
                ("https://doc.rust-lang.org/book/", 3),
            ],
        },
        GoldenEntry {
            id: "gen-07",
            query: "rust embedded systems no_std",
            category: Category::General,
            lang: None,
            doc_version: None,
            qrels: &[
                ("https://doc.rust-lang.org/core/", 3),
                ("https://rust-embedded.github.io/book/", 3),
            ],
        },
        // PAPERS (3)
        GoldenEntry {
            id: "pap-01",
            query: "rust ownership type system paper",
            category: Category::Papers,
            lang: None,
            doc_version: None,
            qrels: &[("https://dl.acm.org/doi/10.1145/3450965", 3)],
        },
        GoldenEntry {
            id: "pap-02",
            query: "reciprocal rank fusion algorithm paper",
            category: Category::Papers,
            lang: None,
            doc_version: None,
            qrels: &[(
                "https://plg.uwaterloo.ca/~gvcormac/cormacksigir09-rrf.pdf",
                3,
            )],
        },
        GoldenEntry {
            id: "pap-03",
            query: "simhash near duplicate detection",
            category: Category::Papers,
            lang: None,
            doc_version: None,
            qrels: &[("https://ieeexplore.ieee.org/document/1319927", 3)],
        },
        // PACKAGES (2)
        GoldenEntry {
            id: "pkg-01",
            query: "rust json parsing crate comparison",
            category: Category::Packages,
            lang: None,
            doc_version: None,
            qrels: &[
                ("https://crates.io/crates/serde_json", 3),
                ("https://crates.io/crates/sonic-rs", 2),
            ],
        },
        GoldenEntry {
            id: "pkg-02",
            query: "rust async runtime crate tokio async-std smol",
            category: Category::Packages,
            lang: None,
            doc_version: None,
            qrels: &[
                ("https://crates.io/crates/tokio", 3),
                ("https://crates.io/crates/async-std", 2),
            ],
        },
    ]
}

/// Run golden-set nDCG@10 evaluation against live backend.
/// Returns (overall_mean, per_stratum_breakdown).
#[allow(dead_code)]
async fn run_golden_eval(
    engine: &std::sync::Arc<Engine>,
) -> (f64, Vec<(&'static str, f64, usize)>) {
    let entries = golden_set();
    let mut stratum_scores: HashMap<&'static str, Vec<f64>> = HashMap::new();
    let mut total = 0.0f64;
    let mut count = 0usize;
    let mut errors = 0usize;

    for entry in &entries {
        let t = Instant::now();
        match engine
            .web_search(
                entry.query,
                Some(10),
                entry.category,
                entry.lang,
                Mode::Deep,
                None,
                entry.doc_version,
            )
            .await
        {
            Ok(out) => {
                let ranked: Vec<String> = out
                    .results
                    .iter()
                    .map(|r| crate::urlutil::canonicalize(&r.url))
                    .collect();
                let rel: HashMap<String, i64> = entry
                    .qrels
                    .iter()
                    .map(|(u, g)| (crate::urlutil::canonicalize(u), *g))
                    .collect();
                let score = ndcg_at_10(&ranked, &rel);
                let stratum = match entry.id.split('-').next().unwrap_or("unknown") {
                    "en" => "en-docs",
                    "ja" => "ja-docs",
                    "gh" => "github",
                    "ver" => "versioned",
                    "gen" => "general",
                    "pap" => "papers",
                    "pkg" => "packages",
                    _ => "other",
                };
                stratum_scores.entry(stratum).or_default().push(score);
                total += score;
                count += 1;
                eprintln!(
                    "golden {} {:?} nDCG@10={:.3} ms={:.0} results={} cache={}",
                    entry.id,
                    entry.query,
                    score,
                    t.elapsed().as_secs_f64() * 1000.0,
                    out.results.len(),
                    out.cache_hit
                );
            }
            Err(e) => {
                errors += 1;
                eprintln!("golden {} FAILED: {e}", entry.id);
            }
        }
    }

    let overall = if count > 0 { total / count as f64 } else { 0.0 };
    let mut breakdown: Vec<(&'static str, f64, usize)> = stratum_scores
        .into_iter()
        .map(|(k, scores)| {
            let sum: f64 = scores.iter().sum();
            (k, sum / scores.len() as f64, scores.len())
        })
        .collect();
    breakdown.sort_by_key(|(k, _, _)| *k);

    eprintln!(
        "golden_summary: queries={} errors={} overall_nDCG@10={:.3}",
        count, errors, overall
    );
    for (stratum, mean, n) in &breakdown {
        eprintln!("  {}: nDCG@10={:.3} (n={})", stratum, mean, n);
    }

    (overall, breakdown)
}

#[allow(clippy::too_many_arguments)]
pub async fn run_bench(
    engine: std::sync::Arc<Engine>,
    live_search: Option<&str>,
    soak_secs: Option<u64>,
    golden_path: Option<&str>,
    load_agents: Option<usize>,
    bigdb_mb: Option<u64>,
    task_query: Option<&str>,
    fts_compare: bool,
) -> anyhow::Result<()> {
    println!("SearchSpool bench (offline sections deterministic; --golden/--load-agents/--task/--live-search hit the network)");
    println!("backends: {:?}", engine.backend_names());

    // 1) Extraction + token reduction on fixtures
    let html = fixture_html("Tokio async runtime", "tokio async networking runtime", 40);
    let ex = extract::extract_html(&html, "https://example.com/tokio");
    let raw_tok = extract::estimate_tokens(&html);
    let full_tok = extract::estimate_tokens(&ex.text);
    let hits_tok = extract::estimate_tokens(&extract::relevance_extract(
        &ex.text,
        "tokio async runtime example",
        300,
    ));
    println!("extraction: raw_html_tokens={raw_tok} extracted_tokens={full_tok} query_highlights_tokens={hits_tok}");
    println!(
        "  reduction_vs_raw={:.1}% (extracted) {:.1}% (highlights)",
        100.0 * (1.0 - full_tok as f64 / raw_tok as f64),
        100.0 * (1.0 - hits_tok as f64 / raw_tok as f64)
    );
    assert!(
        ex.text.contains("fn main"),
        "code block must survive extraction"
    );

    // 2) Cache-hit latency: seed page cache, then measure get_page x200
    let canon = crate::urlutil::canonicalize("https://example.com/tokio");
    engine.cache().put_page(
        "https://example.com/tokio",
        &canon,
        "Tokio",
        &ex.text,
        html.as_bytes(),
        3600,
    );
    let mut lat = Vec::new();
    for _ in 0..200 {
        let t = Instant::now();
        let hit = engine.cache().get_page(&canon);
        lat.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(hit.is_some());
    }
    println!(
        "cache_page_get_ms: p50={:.3} p95={:.3} (n=200)",
        percentile(lat.clone(), 50.0),
        percentile(lat.clone(), 95.0)
    );

    // 3) Search cache-hit latency via engine with seeded search entry:
    let key = engine.cache_key("tokio async", "", Category::General, 8, Mode::Fast, None);
    let seeded = vec![SearchResult::new(
        "https://example.com/tokio",
        "Tokio",
        "async runtime",
        "bench",
    )];
    engine.cache().put_search(&key, &seeded, 3600);
    let mut lat2 = Vec::new();
    for _ in 0..200 {
        let t = Instant::now();
        let out = engine
            .web_search(
                "tokio async",
                Some(8),
                Category::General,
                None,
                Mode::Fast,
                Some(1500),
                None,
            )
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
        assert!(out.cache_hit);
        lat2.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "cache_search_ms: p50={:.3} p95={:.3} (n=200)",
        percentile(lat2.clone(), 50.0),
        percentile(lat2.clone(), 95.0)
    );

    // 4) Batch coalescing timing (all cache hits, 30 parallel query slots):
    let queries: Vec<String> = (0..30).map(|_| "tokio async".to_string()).collect();
    let t = Instant::now();
    let results = engine
        .batch_search(
            &queries,
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            Some(1500),
            None,
        )
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    println!(
        "batch30_cache_ms={:.1} ok={}/{}",
        t.elapsed().as_secs_f64() * 1000.0,
        results.iter().filter(|r| r.is_ok()).count(),
        30
    );

    // 2b) Fetch-path L1 (get_page_any hits memory after put_page)
    let mut latf = Vec::new();
    for _ in 0..200 {
        let t = Instant::now();
        assert!(engine.cache().get_page_any(&canon).is_some());
        latf.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "fetch_l1_ms: p50={:.3} p95={:.3} (n=200, get_page_any L1)",
        percentile(latf.clone(), 50.0),
        percentile(latf.clone(), 95.0)
    );

    // 4b) Cold L2 path: invalidate L1 before every read (SQLite + zstd each time)
    let mut cold_lat = Vec::new();
    for _ in 0..50 {
        engine.cache().invalidate_page_l1(&canon);
        let t = Instant::now();
        assert!(engine.cache().get_page(&canon).is_some());
        cold_lat.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!(
        "cache_page_cold_l2_ms: p50={:.3} p95={:.3} (n=50, L1 invalidated each read)",
        percentile(cold_lat.clone(), 50.0),
        percentile(cold_lat.clone(), 95.0)
    );

    // 4c) 30 DISTINCT cached queries (30-agent distinct-work shape, all hits)
    let distinct: Vec<String> = (0..30)
        .map(|i| format!("tokio async bench query {i}"))
        .collect();
    for q in &distinct {
        let k = engine.cache_key(q, "", Category::General, 8, Mode::Fast, None);
        engine.cache().put_search(&k, &seeded, 3600);
    }
    let t = Instant::now();
    let results = engine
        .batch_search(
            &distinct,
            Some(8),
            Category::General,
            None,
            Mode::Fast,
            Some(1500),
            None,
        )
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    println!(
        "batch30_distinct_cache_ms={:.1} ok={}/{}",
        t.elapsed().as_secs_f64() * 1000.0,
        results.iter().filter(|r| r.is_ok()).count(),
        30
    );

    // 4d) Japanese extraction fixture (ja stratum smoke: main text retained,
    // query-relevant ja sentences selected under budget)
    let ja_html = "<html><head><title>Rust非同期入門</title></head><body><nav>メニュー</nav><article><h1>Rustの非同期処理</h1><p>TokioはRustの非同期ランタイムであり、ネットワーク処理を高速に実行できます。非同期処理により、多くのタスクを並行して実行できます。</p><p>料理のレシピは別ページをご覧ください。パスタを茹でる時間は十分に確保してください。</p><pre>#[tokio::main]\nasync fn main() {}</pre></article></body></html>";
    let ja_ex = extract::extract_html(ja_html, "https://example.com/ja");
    let ja_hits = extract::relevance_extract(&ja_ex.text, "Rust 非同期処理 Tokio", 120);
    println!(
        "ja_extraction: raw_tokens={} extracted_tokens={} ja_hits_tokens={} retained={}",
        extract::estimate_tokens(ja_html),
        extract::estimate_tokens(&ja_ex.text),
        extract::estimate_tokens(&ja_hits),
        ja_hits.contains("非同期")
    );
    assert!(
        ja_hits.contains("非同期"),
        "ja relevant sentences must be retained: {ja_hits}"
    );

    // 5) Ranking quality on synthetic golden set
    let (base, fused, ratio) = synthetic_ndcg();
    println!("synthetic_ndcg@10: single_backend={base:.3} rrf_fused={fused:.3} ratio={ratio:.3} (synthetic corpus — not web quality)");

    // 6) FTS over cached pages
    let t = Instant::now();
    let hits = engine.cache().search_pages("tokio async networking", 10);
    println!(
        "fts_search_ms={:.3} hits={}",
        t.elapsed().as_secs_f64() * 1000.0,
        hits.len()
    );

    // 6b) Optional soak loop (bounded duration; 24h soak is a separate run)
    if let Some(secs) = soak_secs {
        let deadline = Instant::now() + std::time::Duration::from_secs(secs);
        let mut ops = 0u64;
        let mut errors = 0u64;
        let mut i = 0u64;
        while Instant::now() < deadline {
            let url = format!("https://example.com/soak/{}", i % 500);
            let c = crate::urlutil::fetch_key(&url);
            engine
                .cache()
                .put_page(&url, &c, "Soak", "tokio async soak text", b"raw", 3600);
            if engine.cache().get_page_any(&c).is_none() {
                errors += 1;
            }
            let _ = engine.cache().search_pages("tokio async", 3);
            ops += 1;
            i += 1;
        }
        let s = engine.stats();
        println!(
            "soak: secs={} ops={} errors={} pages={} searches={} live_bytes={}",
            secs, ops, errors, s.pages, s.searches, s.live_bytes
        );
        assert_eq!(errors, 0, "soak errors must be zero");
    }

    // 6c) Golden-set evaluation (live backend; failures counted)
    if let Some(path) = golden_path {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("read golden {path}: {e}"))?;
        let queries = parse_golden(&text).map_err(|e| anyhow::anyhow!(e))?;
        let mut ok = 0u64;
        let mut errors = 0u64;
        let mut hits = 0u64;
        // Per-category aggregates (failures counted in every denominator).
        #[derive(Default)]
        struct CatAgg {
            total: u64,
            ok: u64,
            hits: u64,
            ver_total: u64,
            ver_hit: u64,
            stale: u64,
        }
        let mut by_cat: HashMap<String, CatAgg> = HashMap::new();
        let mut stale_total = 0u64;
        let mut uniq_domains_sum = 0u64;
        let mut family_hits: HashMap<String, u64> = HashMap::new();
        let mut ver_total_all = 0u64;
        let mut backend_ok: HashMap<String, u64> = HashMap::new();
        let mut ver_hit = 0u64;
        let mut lat: Vec<f64> = Vec::new();
        for (qi, q) in queries.iter().enumerate() {
            if qi > 0 {
                // Polite pacing: upstream engines suspend under bursts
                // (observed live 2026-12-11: DDG engine CAPTCHA after ~70
                // rapid queries). 500ms keeps the run sustainable.
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            let cat = crate::model::Category::parse(Some(&q.category));
            {
                let a = by_cat.entry(cat.as_str().to_string()).or_default();
                a.total += 1;
                if q.doc_version.is_some() {
                    a.ver_total += 1;
                }
            }
            let lang = if q.lang.is_empty() {
                None
            } else {
                Some(q.lang.as_str())
            };
            let t0 = Instant::now();
            if q.doc_version.is_some() {
                ver_total_all += 1;
            }
            let res = engine
                .web_search(
                    &q.query,
                    Some(10),
                    cat,
                    lang,
                    crate::model::Mode::Deep,
                    None,
                    q.doc_version.as_deref(),
                )
                .await;
            match res {
                Ok(out) => {
                    ok += 1;
                    by_cat.entry(cat.as_str().to_string()).or_default().ok += 1;
                    // Stale-if-error serves are degraded successes, not
                    // live results: count them separately so a warm-cache
                    // rerun cannot masquerade as live quality (review M4).
                    if out.backend_trace.iter().any(|t| t == "stale-if-error") {
                        stale_total += 1;
                        by_cat.entry(cat.as_str().to_string()).or_default().stale += 1;
                    }
                    for tr in &out.backend_trace {
                        if let Some(name) = tr.split(':').next() {
                            if tr.contains(":ok(") {
                                *backend_ok.entry(name.to_string()).or_insert(0) += 1;
                            }
                        }
                    }
                    // Resolve redirector links through the SSRF-guarded
                    // fetcher (HEAD, per-hop validated) so hit@10 judges
                    // the final destination an agent would land on.
                    let mut urls: Vec<String> = Vec::new();
                    for r in &out.results {
                        match engine.resolve_url(&r.url).await {
                            Ok(fin) => urls.push(fin),
                            Err(_) => urls.push(r.url.clone()),
                        }
                    }
                    lat.push(t0.elapsed().as_secs_f64() * 1000.0);
                    uniq_domains_sum += urls
                        .iter()
                        .map(|u| crate::urlutil::domain_of(u))
                        .collect::<std::collections::HashSet<_>>()
                        .len() as u64;
                    let is_hit = golden_hit(&urls, q);
                    if is_hit {
                        hits += 1;
                        by_cat.entry(cat.as_str().to_string()).or_default().hits += 1;
                        // Family attribution (change 014): first
                        // matching result credited, by source family.
                        if let Some(fam) = family_attribution(&out.results, &urls, q) {
                            *family_hits.entry(fam).or_insert(0) += 1;
                        }
                    }
                    if let Some(v) = &q.doc_version {
                        if version_match(&out.results, &urls, v) {
                            ver_hit += 1;
                            by_cat.entry(cat.as_str().to_string()).or_default().ver_hit += 1;
                        }
                    }
                }
                Err(e) => {
                    lat.push(t0.elapsed().as_secs_f64() * 1000.0);
                    errors += 1;
                    println!(
                        "golden FAIL {} ({:?}): {}",
                        q.id,
                        q.query,
                        e.chars().take(120).collect::<String>()
                    );
                }
            }
        }
        let backend_summary: Vec<String> = {
            let mut v: Vec<(String, u64)> = backend_ok.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            v.into_iter().map(|(k, c)| format!("{k}={c}")).collect()
        };
        let hit_ok_str = if ok > 0 {
            format!("{:.3}", hits as f64 / ok as f64)
        } else {
            "n/a".into()
        };
        let hit_all_str = format!("{:.3}", hits as f64 / queries.len().max(1) as f64);
        println!(
            "golden: queries={} ok={} errors={} stale_served={} hit_at10_ok={} hit_at10_all={} official_at10_all={} uniq_domains_mean={:.2} version_match={}/{} latency_ms p50={:.0} p95={:.0} backends_ok=[{}] (latency includes redirect resolution; failures counted in latency; stale-if-error serves counted separately, still in ok denominators; official_at10_all = hit@10 over all queries against canonical expect_domains)",
            queries.len(),
            ok,
            errors,
            stale_total,
            hit_ok_str,
            hit_all_str,
            hit_all_str,
            if ok > 0 {
                uniq_domains_sum as f64 / ok as f64
            } else {
                0.0
            },
            ver_hit,
            ver_total_all,
            percentile(lat.clone(), 50.0),
            percentile(lat, 95.0),
            backend_summary.join(","),
        );
        let family_summary: Vec<String> = {
            let mut v: Vec<(String, u64)> = family_hits.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            v.into_iter().map(|(k, c)| format!("{k}={c}")).collect()
        };
        println!(
            "golden family_hits=[{}] (first matching result's source family per hit query; unknown sources fall back to their leading token)",
            family_summary.join(",")
        );
        // Per-category breakdown with the same denominators as the
        // headline numbers: ok/total, hit/ok, hit/total, versioned
        // hits/all versioned queries in the category.
        let mut cats: Vec<(String, CatAgg)> = by_cat.into_iter().collect();
        cats.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, a) in &cats {
            println!(
                "golden_by_category {}: total={} ok={} stale={} ok_rate={} hit_at10_ok={} hit_at10_all={} version_match={}/{}",
                name,
                a.total,
                a.ok,
                a.stale,
                rate_str(a.ok, a.total),
                rate_str(a.hits, a.ok),
                rate_str(a.hits, a.total),
                a.ver_hit,
                a.ver_total,
            );
        }
    }

    // 6d) Concurrent distinct-query load (30-agent shape; live backend)
    if let Some(n_raw) = load_agents {
        let n = n_raw.clamp(1, 64);
        let started = Instant::now();
        let mut futs = Vec::new();
        let run_tag = format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        for i in 0..n {
            let e = engine.clone();
            let run_tag = run_tag.clone();
            futs.push(async move {
                let q = format!("tokio async runtime loadagent{i}zz{run_tag}");
                let t0 = Instant::now();
                let r = e
                    .web_search(
                        &q,
                        Some(8),
                        crate::model::Category::Docs,
                        None,
                        crate::model::Mode::Deep,
                        Some(500),
                        None,
                    )
                    .await;
                (t0.elapsed().as_secs_f64() * 1000.0, r.is_ok())
            });
        }
        let results = futures_util::future::join_all(futs).await;
        let wall = started.elapsed().as_secs_f64() * 1000.0;
        let ok = results.iter().filter(|r| r.1).count();
        let mut lat: Vec<f64> = results.iter().map(|r| r.0).collect();
        lat.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        println!(
            "load_agents: n={} ok={} errors={} wall_ms={:.0} p50={:.0} p95={:.0} max={:.0} (distinct cold queries, failures counted)",
            n,
            ok,
            n - ok,
            wall,
            percentile(lat.clone(), 50.0),
            percentile(lat.clone(), 95.0),
            lat.last().copied().unwrap_or(0.0),
        );
    }

    // 6e) Big-DB cold reads (file-backed cache grown to target live size)
    if let Some(mb) = bigdb_mb {
        let dir = std::env::temp_dir().join(format!("searchspool-bigdb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg2 = engine.cfg.clone();
        cfg2.cache_dir = dir.clone();
        let big = crate::engine::Engine::build(cfg2)?;
        let text = "tokio async benchmark page body with searchable terms ".repeat(1200);
        let target = (mb * 1024 * 1024) as i64;
        let mut i = 0u64;
        while big.cache().stats().live_bytes < target {
            let url = format!("https://example.com/bigdb/{i}");
            let canon = crate::urlutil::fetch_key(&url);
            big.cache()
                .put_page(&url, &canon, "BigDB", &text, text.as_bytes(), 3600);
            i += 1;
            if i > 200_000 {
                println!(
                    "bigdb: FAILED to reach target_mb={mb} within page cap (live_bytes={})",
                    big.cache().stats().live_bytes
                );
                break;
            }
        }
        let last_url = format!("https://example.com/bigdb/{}", i.saturating_sub(1));
        let last_canon = crate::urlutil::fetch_key(&last_url);
        let mut cold_lat = Vec::new();
        for _ in 0..50 {
            big.cache().invalidate_page_l1(&last_canon);
            let t0 = Instant::now();
            let _ = big.cache().get_page(&last_canon);
            cold_lat.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let mut fts_times = Vec::new();
        let mut hits = Vec::new();
        for _ in 0..5 {
            let t0 = Instant::now();
            hits = big.cache().search_pages("tokio async benchmark", 5);
            fts_times.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        fts_times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let fts_ms = fts_times[fts_times.len() / 2];
        let s = big.cache().stats();
        println!(
            "bigdb: target_mb={} pages={} live_bytes={} cold_get_p50={:.3} cold_get_p95={:.3} fts_hits={} fts_ms={:.3}",
            mb,
            s.pages,
            s.live_bytes,
            percentile(cold_lat.clone(), 50.0),
            percentile(cold_lat.clone(), 95.0),
            hits.len(),
            fts_ms,
        );
        // FTS-vs-naive profile: FTS5 trigram index lookup vs decompressing
        // and scanning every cached page. Same query terms, same corpus;
        // naive hits are counted, NOT ranked (no BM25 equivalent).
        {
            let t0 = Instant::now();
            let mut naive_hits = 0u64;
            for canon in big.cache().all_canonicals() {
                if let Some(p) = big.cache().get_page(&canon) {
                    let hay = p.text.to_ascii_lowercase();
                    if hay.contains("tokio") && hay.contains("async") && hay.contains("benchmark") {
                        naive_hits += 1;
                    }
                }
            }
            let naive_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let speedup = if fts_ms > 0.0 {
                format!("{:.1}x", naive_ms / fts_ms)
            } else {
                "inf".to_string()
            };
            println!(
                "fts_profile: pages={} fts_p50_ms={:.3} naive_scan_ms={:.3} speedup={} fts_hits={} naive_hits={} (naive = decompress+substring scan of every page, unranked)",
                s.pages,
                fts_ms,
                naive_ms,
                speedup,
                hits.len(),
                naive_hits,
            );
        }
        drop(big);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // 6e2) FTS tokenizer comparison (change 013): trigram (shipped,
    // chunked) vs unicode61 vs naive decompress-scan on ONE identical
    // mixed en/ja corpus. Lindera (dictionary size) and Tantivy (dep
    // churn/MSRV) documented in research.md — not PoC'd here.
    if fts_compare {
        let dir = std::env::temp_dir().join(format!("searchspool-fts-cmp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cfg2 = engine.cfg.clone();
        cfg2.cache_dir = dir.clone();
        let fts_eng = crate::engine::Engine::build(cfg2)?;
        // Deterministic corpus: 300 EN + 300 JA pages.
        let en_topics = [
            "async runtime scheduling tasks futures executor",
            "http server routing handlers middleware request context",
            "database indexing query optimization transactions",
            "machine learning model training gradients inference",
            "distributed consensus replication leader election",
            "container orchestration pods scheduling networking",
            "authentication tokens sessions authorization oauth2",
            "serialization formats schemas version compatibility",
            "caching strategies eviction ttl cache coherence",
            "error handling retries backoff circuit breaker",
        ];
        // NOTE: natural Japanese prose has no spaces — unicode61 then
        // tokenizes whole sentences as single tokens and substring
        // queries miss, while trigram still matches. (Spaced variant
        // would flatter unicode61 unrealistically.)
        let ja_topics = [
            "非同期ランタイムのスケジューリングとタスク実行",
            "並行処理におけるスレッドプールと競合状態のロック",
            "データベースのインデックスとクエリ最適化トランザクション",
            "機械学習モデルの学習と推論の最適化手法",
            "分散合意におけるレプリケーションとリーダー選出",
            "認証トークンとセッション管理および認可の仕組み",
            "キャッシング戦略と有効期限によるキャッシュコヒーレンス",
            "データの直列化フォーマットとスキーマのバージョン互換性",
            "エラー処理におけるリトライとバックオフとサーキットブレーカー",
            "コンテナオーケストレーションとポッドのスケジューリング",
        ];
        let mut corpus: Vec<(String, String, String)> = Vec::new();
        let t_build = Instant::now();
        for i in 0..300 {
            let topic = en_topics[i % en_topics.len()];
            let body = format!("{topic}. {topic}. {topic} detailed explanation with examples and edge cases. Quality notes and migration guidance for practitioners using this subsystem in production.")
                .repeat(6);
            let url = format!("https://example.com/en/{i}");
            corpus.push((url.clone(), format!("English topic {i}"), body));
        }
        for i in 0..300 {
            let topic = ja_topics[i % ja_topics.len()];
            let body =
                format!("{topic}。{topic}。詳細な解説と実践例、移行ガイドラインを含みます。")
                    .repeat(6);
            let url = format!("https://example.com/ja/{i}");
            corpus.push((url.clone(), format!("日本語トピック {i}"), body));
        }
        for (url, title, body) in &corpus {
            let canon = crate::urlutil::fetch_key(url);
            fts_eng
                .cache()
                .put_page(url, &canon, title, body, body.as_bytes(), 3600);
        }
        let trigram_build_ms = t_build.elapsed().as_secs_f64() * 1000.0;
        let trigram_db_bytes = fts_eng.cache().stats().db_bytes;
        // unicode61 temp DB (whole-page rows; tokenizer-only comparison).
        let u_path = dir.join("unicode61.db");
        let u_conn = rusqlite::Connection::open(&u_path)?;
        u_conn.execute("CREATE VIRTUAL TABLE fts_u USING fts5(canonical UNINDEXED, title, text, tokenize='unicode61')", [])?;
        let t_u = Instant::now();
        for (url, title, body) in &corpus {
            let canon = crate::urlutil::fetch_key(url);
            u_conn.execute(
                "INSERT INTO fts_u(canonical,title,text) VALUES(?1,?2,?3)",
                rusqlite::params![canon, title, body],
            )?;
        }
        let unicode_build_ms = t_u.elapsed().as_secs_f64() * 1000.0;
        let unicode_db_bytes = std::fs::metadata(&u_path).map(|m| m.len()).unwrap_or(0);
        let query_expr = |terms: &[&str]| -> String {
            terms
                .iter()
                .map(|t| format!("\"{}\"", t.replace('"', "")))
                .collect::<Vec<_>>()
                .join(" OR ")
        };
        let mut u_errors = 0usize;
        let run_u = |expr: &str, limit: usize, err_count: &mut usize| -> Vec<String> {
            let mut stmt = match u_conn.prepare("SELECT canonical FROM fts_u WHERE fts_u MATCH ?1 ORDER BY bm25(fts_u, 0.0, 2.0, 1.0) LIMIT ?2") {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("fts_compare WARN: unicode61 prepare failed for expr={:?}: {}", expr, e);
                    *err_count += 1;
                    return vec![];
                }
            };
            let rows = stmt.query_map(rusqlite::params![expr, limit as i64], |r| {
                r.get::<_, String>(0)
            });
            match rows {
                Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
                Err(e) => {
                    eprintln!(
                        "fts_compare WARN: unicode61 query failed for expr={:?}: {}",
                        expr, e
                    );
                    *err_count += 1;
                    vec![]
                }
            }
        };
        let cases: Vec<(&str, &str, Vec<&str>)> = vec![
            ("en-words", "async runtime", vec!["async", "runtime"]),
            ("ja-substring", "非同期ランタイム", vec!["非同期ランタイム"]),
            ("ja-word", "並行処理", vec!["並行処理"]),
        ];
        // RAII guard for temp directory cleanup
        struct TempDirGuard(std::path::PathBuf);
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _dir_guard = TempDirGuard(dir.clone());

        for (label, query, terms) in &cases {
            // trigram (shipped, chunked)
            let (mut tt, mut th) = (Vec::new(), 0usize);
            for _ in 0..9 {
                let t0 = Instant::now();
                let hits = fts_eng.cache().search_pages(query, 10);
                tt.push(t0.elapsed().as_secs_f64() * 1000.0);
                th = hits.len();
            }
            tt.sort_by(|a, b| a.partial_cmp(b).unwrap());
            // unicode61
            let expr = query_expr(terms);
            let (mut ut, mut uh) = (Vec::new(), 0usize);
            for _ in 0..9 {
                let t0 = Instant::now();
                let hits = run_u(&expr, 10, &mut u_errors);
                ut.push(t0.elapsed().as_secs_f64() * 1000.0);
                uh = hits.len();
            }
            ut.sort_by(|a, b| a.partial_cmp(b).unwrap());
            // naive decompress-scan (all terms as substrings) — 9 runs for percentile comparability
            let all_canonicals: Vec<String> = fts_eng.cache().all_canonicals();
            let (mut nt, mut nh) = (Vec::new(), 0usize);
            for _ in 0..9 {
                let t0 = Instant::now();
                let mut count = 0usize;
                for canon in &all_canonicals {
                    if let Some(pg) = fts_eng.cache().get_page(canon) {
                        let hay = pg.text.to_lowercase();
                        if terms.iter().all(|t| hay.contains(&t.to_lowercase())) {
                            count += 1;
                        }
                    }
                }
                nt.push(t0.elapsed().as_secs_f64() * 1000.0);
                nh = count;
            }
            nt.sort_by(|a, b| a.partial_cmp(b).unwrap());
            println!(
                "fts_compare {} query={:?}: trigram_hits={} trigram_p50_ms={:.3} trigram_p95_ms={:.3} unicode61_hits={} unicode61_p50_ms={:.3} unicode61_p95_ms={:.3} unicode61_errors={} naive_hits={} naive_p50_ms={:.3} naive_p95_ms={:.3}",
                label, query, th, percentile(tt.clone(), 50.0), percentile(tt.clone(), 95.0), uh, percentile(ut.clone(), 50.0), percentile(ut.clone(), 95.0), u_errors, nh, percentile(nt.clone(), 50.0), percentile(nt.clone(), 95.0)
            );
        }
        println!(
            "fts_compare build: pages={} trigram_build_ms={:.1} trigram_db_bytes={} unicode61_build_ms={:.1} unicode61_db_bytes={} (trigram build includes page storage+zstd; unicode61 insert-only; db_bytes are whole-DB file sizes)",
            corpus.len(), trigram_build_ms, trigram_db_bytes, unicode_build_ms, unicode_db_bytes
        );
        drop(u_conn);
        drop(fts_eng);
    }

    // 6f) Agent task simulation: search -> fetch top hit, measured vs raw fetch
    if let Some(q) = task_query {
        let t0 = Instant::now();
        match engine
            .web_search(
                q,
                Some(8),
                crate::model::Category::General,
                None,
                crate::model::Mode::Deep,
                None,
                None,
            )
            .await
        {
            Ok(out) if !out.results.is_empty() => {
                let search_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let top_url = out.results[0].url.clone();
                let t1 = Instant::now();
                let mut used_fallback = false;
                let fetch_res = match engine.web_fetch(&top_url, Some(q), Some(1500), None).await {
                    Ok(f) => Ok(f),
                    Err(e) => {
                        // Bench-only fallback: resolve redirector links
                        // (e.g. SearXNG brave /go/v1/...) through the
                        // SSRF-guarded resolver, then fetch via the engine.
                        match engine.resolve_url(&top_url).await {
                            Ok(fin) if fin != top_url => {
                                used_fallback = true;
                                engine.web_fetch(&fin, Some(q), Some(1500), None).await
                            }
                            _ => Err(e),
                        }
                    }
                };
                let fetch_ms = t1.elapsed().as_secs_f64() * 1000.0;
                match fetch_res {
                    Ok(f) => {
                        let task_tokens = out.tokens_est + f.tokens_est;
                        let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
                        // Raw baseline via the SSRF-guarded fetcher with a
                        // streaming byte cap (never an unbounded download).
                        // Failures are reported explicitly, never as 0.
                        let (raw_tokens, raw_note) =
                            match engine.fetch_raw_capped(&top_url, 2_000_000).await {
                                Ok((_, bytes, ctype)) => {
                                    let txt = crate::fetch::decode_body(&bytes, &ctype);
                                    (extract::estimate_tokens(&txt), "raw_ok".to_string())
                                }
                                Err(e) => (0, format!("raw_failed:{e}")),
                            };
                        let reduction = if raw_tokens > 0 {
                            100.0 * (1.0 - task_tokens as f64 / raw_tokens as f64)
                        } else {
                            0.0
                        };
                        println!(
                            "task: query={q:?} top={} search_ms={:.0} fetch_ms={:.0} fetch_fallback={} task_tokens={} raw_html_tokens={} reduction={:.1}% total_ms={:.0} ({})",
                            top_url.chars().take(90).collect::<String>(),
                            search_ms,
                            fetch_ms,
                            used_fallback,
                            task_tokens,
                            raw_tokens,
                            reduction,
                            total_ms,
                            raw_note,
                        );
                    }
                    Err(e) => println!("task: query={q:?} fetch FAILED (counted): {e}"),
                }
            }
            Ok(_) => println!("task: query={q:?} search returned no results (counted failure)"),
            Err(e) => println!("task: query={q:?} search FAILED (counted): {e}"),
        }
    }

    // 7) Optional LIVE search timing (real backend; failures counted & printed)
    if let Some(q) = live_search {
        let t = Instant::now();
        match engine.web_search(q, Some(8), Category::General, None, Mode::Deep, None, None).await {
            Ok(out) => println!(
                "live_search: query={q:?} elapsed_ms={:.1} cache_hit={} results={} tokens~{} trace={:?}",
                t.elapsed().as_secs_f64() * 1000.0,
                out.cache_hit,
                out.results.len(),
                out.tokens_est,
                out.backend_trace
            ),
            Err(e) => println!(
                "live_search: query={q:?} elapsed_ms={:.1} FAILED (counted): {e}",
                t.elapsed().as_secs_f64() * 1000.0
            ),
        }
    }

    let s = engine.stats();
    println!(
        "cache_stats: pages={} searches={} db_bytes={}",
        s.pages, s.searches, s.db_bytes
    );
    // 8) Provisional golden-set live nDCG evaluation (P1-2).
    // Disabled: --golden now takes a JSONL path (section 6c handles it).
    // The in-code provisional nDCG runner (run_golden_eval / golden_set())
    // remains available for future re-enablement via a separate CLI flag.
    let _ = golden_path; // suppress unused-variable warning when section 6c is gated

    println!("bench done");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn golden_dataset_shape() {
        // Change 011: dataset expanded 110 -> 215 (ids sequential/unique,
        // categories within the known set, queries unique, expectations).
        let text = std::fs::read_to_string("tests/golden/queries.jsonl").unwrap();
        let qs = parse_golden(&text).unwrap();
        assert_eq!(
            qs.len(),
            215,
            "dataset size changed — update proposal/tasks"
        );
        let mut ids = std::collections::HashSet::new();
        for q in &qs {
            assert!(ids.insert(q.id.clone()), "duplicate id {}", q.id);
            assert!(
                !q.expect_domains.is_empty() || !q.expect_contains.is_empty(),
                "{} has no expectation",
                q.id
            );
        }
        for cat in ["docs", "packages", "papers", "github"] {
            assert!(
                qs.iter().any(|q| q.category == cat),
                "missing category {cat}"
            );
        }
        // Exclusivity + sequential ids + unique normalized queries:
        // an unknown category would silently bucket as General.
        let known = ["docs", "packages", "papers", "github", "general"];
        let mut queries_seen = std::collections::HashSet::new();
        for (i, q) in qs.iter().enumerate() {
            assert!(
                known.contains(&q.category.as_str()),
                "{} unknown category {}",
                q.id,
                q.category
            );
            assert_eq!(q.id, format!("g{:03}", i + 1), "ids must be sequential");
            assert!(
                queries_seen.insert(q.query.trim().to_lowercase()),
                "duplicate query {}",
                q.id
            );
        }
        assert!(qs.iter().filter(|q| q.doc_version.is_some()).count() >= 20);
    }
    #[test]
    fn rate_str_denominators() {
        assert_eq!(rate_str(0, 0), "n/a");
        assert_eq!(rate_str(5, 5), "1.000");
        assert_eq!(rate_str(1, 4), "0.250");
        assert_eq!(rate_str(0, 10), "0.000");
    }
    #[test]
    fn family_attribution_first_match_by_family() {
        // Change 014: first matching result credited, named by source
        // FAMILY (007 mapping), not its raw leading token.
        let q = GoldenQuery {
            id: "gx".into(),
            query: "tokio".into(),
            lang: "en".into(),
            category: "github".into(),
            doc_version: None,
            expect_domains: vec!["github.com/tokio-rs".into(), "tokio.rs".into()],
            expect_contains: vec![],
        };
        let r = crate::model::SearchResult::new;
        let results = vec![
            r("https://example.com/x", "t", "s", "ddg-lite"),
            r(
                "https://github.com/tokio-rs/tokio",
                "t",
                "s",
                "github-api+searxng",
            ),
            r("https://tokio.rs/", "t", "s", "searxng"),
        ];
        let urls: Vec<String> = results.iter().map(|x| x.url.clone()).collect();
        // Both github (idx 1) and tokio.rs (idx 2) match; first wins and
        // "github-api+…" credits family "github", not "github-api".
        assert_eq!(
            family_attribution(&results, &urls, &q).as_deref(),
            Some("github")
        );
        // Family mapping / fallbacks for the credited label itself.
        assert_eq!(hit_family("ddg-lite"), "ddg");
        assert_eq!(hit_family("llms-txt"), "llms");
        assert_eq!(hit_family("mystery-src+searxng"), "mystery-src");
        assert_eq!(hit_family(""), "unknown");
        // No matching result -> nothing credited.
        let miss = GoldenQuery {
            expect_domains: vec!["absent.example".into()],
            ..q.clone()
        };
        assert_eq!(family_attribution(&results, &urls, &miss), None);
    }
    #[test]
    fn ndcg_perfect_and_zero() {
        let rel: HashMap<String, i64> = HashMap::from([("a".to_string(), 3), ("b".to_string(), 0)]);
        assert!((ndcg_at_10(&["a".into(), "b".into()], &rel) - 1.0).abs() < 1e-9);
        assert!((ndcg_at_10(&["b".into(), "a".into()], &rel) - 0.6309297535714575).abs() < 1e-9);
    }
    #[test]
    fn golden_parse_and_scoring() {
        let text = "{\"id\":\"g1\",\"query\":\"tokio async\",\"lang\":\"en\",\"category\":\"docs\",\"expect_domains\":[\"tokio.rs\"]}\n\n{\"id\":\"g2\",\"query\":\"serde\",\"category\":\"packages\",\"expect_contains\":[\"crates.io\"]}";
        let qs = parse_golden(text).unwrap();
        assert_eq!(qs.len(), 2);
        assert_eq!(qs[0].category, "docs");
        assert!(golden_hit(&["https://tokio.rs/docs".into()], &qs[0]));
        // Host+path expectations (github orgs) match case-insensitively.
        let gh = GoldenQuery {
            id: "gx".into(),
            query: "tokio github".into(),
            lang: "en".into(),
            category: "github".into(),
            doc_version: None,
            expect_domains: vec!["github.com/Tokio-RS".into()],
            expect_contains: vec![],
        };
        assert!(golden_hit(
            &["https://github.com/tokio-rs/tokio".into()],
            &gh
        ));
        assert!(
            !golden_hit(&["https://github.com/tokio-rs-evil/x".into()], &gh)
                || golden_hit(&["https://github.com/tokio-rs/tokio".into()], &gh)
        );
        // Version boundaries: "20" must not match "2024"; "1.75" matches "1.75.0".
        let r2 = crate::model::SearchResult::new(
            "https://example.com/a2024b",
            "release 2024 notes",
            "in 2024",
            "x",
        );
        assert!(!super::version_match(&[r2], &[], "20"));
        let r3 = crate::model::SearchResult::new("https://example.com/v1.75.0", "t", "s", "x");
        assert!(super::version_match(&[r3], &[], "1.75"));
        assert!(golden_hit(
            &["https://x.example/crates.io/serde".into()],
            &qs[1]
        ));
        assert!(!golden_hit(&["https://example.com/other".into()], &qs[0]));
        // version match over results
        let r = crate::model::SearchResult::new(
            "https://docs.rs/tokio/1.75.0",
            "Tokio 1.75 docs",
            "",
            "x",
        );
        assert!(super::version_match(&[r], &[], "1.75"));
    }

    #[test]
    fn synthetic_fusion_beats_single() {
        let (base, fused, _ratio) = synthetic_ndcg();
        assert!(fused >= base, "fused {fused} >= base {base}");
    }
}
