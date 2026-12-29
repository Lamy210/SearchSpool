//! Local documentation index (SQLite FTS5).
//!
//! Provides a `LocalDoc` model and ingestion helpers for offline / embedded
//! documentation (stdlib, framework docs, GitHub releases, etc.). The schema
//! lives in `schema/local_docs.sql`; callers must execute it on their own
//! connection (the web-page cache does not manage this table).
//!
//! The async [`ingest_from_origin`] function orchestrates discovery (llms.txt /
//! sitemap) → fetch → extract → ingest through the SSRF-guarded Fetcher.
//!
//! See ADR-0016 and `openspec/changes/searchspool-enhancement-roadmap/design.md`.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::SystemTime;

/// Initialize the local_docs schema on the given connection.
///
/// Executes `schema/local_docs.sql` which creates the `local_docs` table,
/// the `local_docs_fts` virtual table, and sync triggers. Safe to call
/// multiple times (uses `IF NOT EXISTS`).
pub fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(include_str!("../schema/local_docs.sql"))
        .map_err(|e| format!("failed to initialize local_docs schema: {e}"))
}

/// Sanitize a user-supplied query string for safe use with FTS5 `MATCH`.
///
/// FTS5 interprets characters like `"`, `*`, `(`, `)`, `-`, `+`, `^`,
/// `{`, `}`, `:`, and `.` as query syntax. This function strips them
/// to prevent injection of unintended FTS operators.
/// Returns an empty string if nothing remains after sanitization.
pub fn sanitize_fts_query(query: &str) -> String {
    query
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Format the current UTC time as an ISO-8601 / RFC 3339 string with
/// millisecond precision (e.g. `2026-12-25T15:30:00.123Z`).
/// Replaces the previous `chrono` dependency to avoid RUSTSEC-2026-0543.
pub fn utc_now_rfc3339_millis() -> String {
    let dur = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs();
    let millis = dur.subsec_millis();

    // Break seconds into date + time components (UTC).
    const SECS_PER_DAY: u64 = 86_400;
    let days = secs / SECS_PER_DAY;
    let rem = secs % SECS_PER_DAY;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;

    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };

    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}.{millis:03}Z")
}

/// A single local documentation entry stored in `local_docs` + `local_docs_fts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalDoc {
    /// Provenance label, e.g. `"rust-std"`, `"tokio-docs"`, `"github-release"`.
    pub source: String,
    /// Optional version tag (`"1.85.0"`, `"v2.0.3"`, …).
    pub doc_version: Option<String>,
    /// Canonical URL or synthetic key (`"rust-std::vec::Vec"`).
    pub url: String,
    /// Human-readable title.
    pub title: String,
    /// Extracted plaintext body (already stripped of markup).
    pub body: String,
    /// ISO-8601 UTC timestamp of ingestion.
    pub fetched_at: String,
    /// SHA-256 hex digest of `body`; used for dedup and change detection.
    pub content_hash: String,
}

impl LocalDoc {
    /// Build a new `LocalDoc`, computing `content_hash` and `fetched_at` automatically.
    pub fn new(
        source: impl Into<String>,
        url: impl Into<String>,
        title: impl Into<String>,
        body: impl Into<String>,
        doc_version: Option<String>,
    ) -> Self {
        let body = body.into();
        let mut hasher = Sha256::new();
        hasher.update(body.as_bytes());
        let content_hash = hex::encode(hasher.finalize());
        let fetched_at = utc_now_rfc3339_millis();
        Self {
            source: source.into(),
            doc_version,
            url: url.into(),
            title: title.into(),
            body,
            fetched_at,
            content_hash,
        }
    }
}

/// Ingest a batch of `LocalDoc`s into the given database path.
///
/// Writes are performed inside a single transaction for atomicity and to
/// minimise WAL contention (ADR-0008). Duplicate URLs are replaced.
pub fn ingest(docs: &[LocalDoc], db_path: &str) -> Result<usize, String> {
    if docs.is_empty() {
        return Ok(0);
    }
    let conn = rusqlite::Connection::open(db_path).map_err(|e| e.to_string())?;
    conn.pragma_update(None, "busy_timeout", 5000)
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let mut stmt = tx
        .prepare_cached(
            "INSERT OR REPLACE INTO local_docs (source, doc_version, url, title, body, fetched_at, content_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .map_err(|e| e.to_string())?;
    let mut inserted = 0usize;
    for d in docs {
        stmt.execute(rusqlite::params![
            d.source,
            d.doc_version,
            d.url,
            d.title,
            d.body,
            d.fetched_at,
            d.content_hash,
        ])
        .map_err(|e| e.to_string())?;
        inserted += 1;
    }
    drop(stmt);
    tx.commit().map_err(|e| e.to_string())?;
    Ok(inserted)
}

/// Search the local docs FTS index. Returns matching `LocalDoc`s ordered by
/// BM25 rank. The query is sanitized via [`sanitize_fts_query`] before use.
/// Empty or fully-sanitized-away queries return nothing.
pub fn search(db_path: &str, query: &str, limit: usize) -> Result<Vec<LocalDoc>, String> {
    let sanitized = sanitize_fts_query(query);
    if sanitized.is_empty() {
        return Ok(Vec::new());
    }
    let conn = rusqlite::Connection::open(db_path).map_err(|e| e.to_string())?;
    conn.pragma_update(None, "busy_timeout", 5000)
        .map_err(|e| e.to_string())?;
    let sql = "SELECT d.source, d.doc_version, d.url, d.title, d.body, d.fetched_at, d.content_hash
               FROM local_docs_fts f
               JOIN local_docs d ON d.id = f.rowid
               WHERE local_docs_fts MATCH ?1
               ORDER BY bm25(local_docs_fts)
               LIMIT ?2";
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![sanitized, limit as i64], |row| {
            Ok(LocalDoc {
                source: row.get(0)?,
                doc_version: row.get(1)?,
                url: row.get(2)?,
                title: row.get(3)?,
                body: row.get(4)?,
                fetched_at: row.get(5)?,
                content_hash: row.get(6)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(limit);
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// Maximum number of pages to fetch per origin ingestion run.
/// Prevents unbounded crawling from large sitemaps.
pub const MAX_PAGES_PER_INGEST: usize = 64;

/// Discover documentation page URLs from an origin using the llms.txt /
/// sitemap fallback chain (same discovery semantics as `LlmsTxtBackend`).
///
/// Returns up to `max_urls` absolute URLs. Origin-scoped misses (no llms.txt,
/// no sitemap) return an empty vec — not an error.
pub async fn discover_urls(
    fetcher: &crate::fetch::Fetcher,
    origin: &url::Url,
    max_urls: usize,
) -> Vec<String> {
    let origin_s = origin.as_str().trim_end_matches('/').to_string();
    let mut urls = Vec::new();

    // Try llms.txt first.
    for cand in ["/llms.txt", "/llms-full.txt"] {
        let url = format!("{origin_s}{cand}");
        if let Ok(fetched) = fetcher.fetch_url(&url).await {
            if !fetched.is_html {
                let text = crate::fetch::decode_body(&fetched.body, &fetched.content_type);
                let base = url::Url::parse(&fetched.final_url).unwrap_or_else(|_| origin.clone());
                let triples = crate::backend::llmstxt::parse_llms_txt(&text, &base);
                for (_, abs_url, _) in triples {
                    if urls.len() < max_urls && !urls.contains(&abs_url) {
                        urls.push(abs_url);
                    }
                }
                if !urls.is_empty() {
                    return urls;
                }
            }
        }
    }

    // Sitemap fallback.
    let sm_url = format!("{origin_s}/sitemap.xml");
    if let Ok(fetched) = fetcher.fetch_url(&sm_url).await {
        if !fetched.is_html {
            let text = crate::fetch::decode_body(&fetched.body, &fetched.content_type);
            let (mut pages, children) = crate::backend::llmstxt::parse_sitemap(&text);
            // Follow up to 3 child sitemaps if pages are empty.
            for child in children.iter().take(3) {
                if !pages.is_empty() {
                    break;
                }
                if let Ok(cu) = origin.join(child) {
                    if let Ok(cf) = fetcher.fetch_url(cu.as_str()).await {
                        let ct = crate::fetch::decode_body(&cf.body, &cf.content_type);
                        pages = crate::backend::llmstxt::parse_sitemap(&ct).0;
                    }
                }
            }
            for p in pages {
                if urls.len() >= max_urls {
                    break;
                }
                if !urls.contains(&p) {
                    urls.push(p);
                }
            }
        }
    }

    urls
}

/// Ingest documentation pages from an origin into the local_docs index.
///
/// Pipeline: discover URLs (llms.txt → sitemap) → fetch each page via the
/// SSRF-guarded Fetcher → extract plaintext → batch-ingest into SQLite FTS5.
///
/// - `source`: provenance label stored in every `LocalDoc` (e.g. `"tokio-docs"`).
/// - `doc_version`: optional version tag applied to all ingested docs.
/// - Pages that fail to fetch or extract are skipped with a `tracing::warn!`.
/// - At most [`MAX_PAGES_PER_INGEST`] pages are fetched per call.
///
/// Returns the number of documents successfully ingested.
pub async fn ingest_from_origin(
    fetcher: Arc<crate::fetch::Fetcher>,
    origin: &url::Url,
    source: &str,
    doc_version: Option<String>,
    db_path: &str,
) -> Result<usize, String> {
    let urls = discover_urls(&fetcher, origin, MAX_PAGES_PER_INGEST).await;
    if urls.is_empty() {
        tracing::warn!(%origin, "no documentation URLs discovered");
        return Ok(0);
    }

    let mut docs = Vec::with_capacity(urls.len());
    for page_url in &urls {
        match fetcher.fetch_url(page_url).await {
            Ok(fetched) => {
                let raw_text = crate::fetch::decode_body(&fetched.body, &fetched.content_type);
                let (title, body) = if fetched.is_html {
                    let extracted = crate::extract::extract_html(&raw_text, &fetched.final_url);
                    (extracted.title, extracted.text)
                } else {
                    // Markdown / plain text: derive title from first heading or URL.
                    let title = raw_text
                        .lines()
                        .find(|l| l.starts_with('#'))
                        .map(|l| l.trim_start_matches('#').trim().to_string())
                        .unwrap_or_else(|| {
                            url::Url::parse(page_url)
                                .ok()
                                .and_then(|u| {
                                    u.path_segments()
                                        .and_then(|mut s| s.by_ref().last())
                                        .filter(|s| !s.is_empty())
                                        .map(|s| s.to_string())
                                })
                                .unwrap_or_else(|| "page".to_string())
                        });
                    (title, raw_text)
                };

                if body.trim().is_empty() {
                    tracing::warn!(url = %page_url, "empty body after extraction, skipping");
                    continue;
                }

                docs.push(LocalDoc::new(
                    source,
                    &fetched.final_url,
                    title,
                    body,
                    doc_version.clone(),
                ));
            }
            Err(e) => {
                tracing::warn!(url = %page_url, error = %e, "failed to fetch page, skipping");
            }
        }
    }

    if docs.is_empty() {
        return Ok(0);
    }

    ingest(&docs, db_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_hash_is_deterministic() {
        let a = LocalDoc::new("src", "u", "t", "hello world", None);
        let b = LocalDoc::new("src", "u", "t", "hello world", None);
        assert_eq!(a.content_hash, b.content_hash);
    }

    #[test]
    fn sanitize_strips_fts_operators() {
        assert_eq!(sanitize_fts_query("hello AND world"), "hello AND world");
        assert_eq!(sanitize_fts_query("foo*bar"), "foo bar");
        assert_eq!(sanitize_fts_query("\"quoted phrase\""), "quoted phrase");
        assert_eq!(sanitize_fts_query("a-b+c^d"), "a b c d");
        assert_eq!(sanitize_fts_query("!!!***"), "");
        assert_eq!(sanitize_fts_query("  spaces  "), "spaces");
        assert_eq!(sanitize_fts_query("rust::Vec<T>"), "rust Vec T");
    }

    #[test]
    fn init_schema_is_idempotent() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let conn = rusqlite::Connection::open(tmp.path()).unwrap();
        init_schema(&conn).unwrap();
        // Calling again should not fail (IF NOT EXISTS).
        init_schema(&conn).unwrap();
    }

    #[test]
    fn ingest_and_search_roundtrip() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let db = tmp.path().to_str().unwrap();
        let conn = rusqlite::Connection::open(db).unwrap();
        init_schema(&conn).unwrap();
        drop(conn);

        let docs = vec![
            LocalDoc::new(
                "rust-std",
                "std::vec::Vec",
                "Vec<T>",
                "A contiguous growable array type",
                Some("1.85.0".into()),
            ),
            LocalDoc::new(
                "tokio",
                "tokio::spawn",
                "spawn",
                "Spawn a future onto the Tokio runtime",
                None,
            ),
        ];
        assert_eq!(ingest(&docs, db).unwrap(), 2);

        let hits = search(db, "array", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "std::vec::Vec");

        let hits = search(db, "runtime spawn", 10).unwrap();
        assert!(!hits.is_empty());
        assert_eq!(hits[0].url, "tokio::spawn");
    }
}
