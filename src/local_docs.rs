//! Local documentation index (SQLite FTS5).
//!
//! Provides a `LocalDoc` model and ingestion helpers for offline / embedded
//! documentation (stdlib, framework docs, GitHub releases, etc.). The schema
//! lives in `schema/local_docs.sql` and is initialised by `Cache::init_db()`.
//!
//! See ADR-0008 and `openspec/changes/searchspool-enhancement-roadmap/design.md`.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::SystemTime;

/// Errors specific to local-docs operations.
#[derive(Debug, thiserror::Error)]
pub enum LocalDocError {
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("fts query contains invalid syntax after sanitisation")]
    FtsQueryInvalid,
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

/// Format a `SystemTime` as an RFC 3339 / ISO-8601 UTC string with millisecond
/// precision, using only the standard library.
fn format_rfc3339_millis(ts: SystemTime) -> String {
    let d = ts
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = d.as_secs();
    let millis = d.subsec_millis();

    // Civil date/time from Unix epoch seconds (UTC).
    // Algorithm derived from Howard Hinnant's civil_from_days.
    let days = (secs / 86_400) as i64;
    let time_of_day = (secs % 86_400) as u32;
    let hour = time_of_day / 3600;
    let minute = (time_of_day % 3600) / 60;
    let second = time_of_day % 60;

    // Shift epoch from 1970-01-01 to 0000-03-01 for easier leap-year math.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32; // day of era [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // year of era
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // day of year [0, 365]
    let mp = (5 * doy + 2) / 153; // month proxy [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // day [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // month [1, 12]
    let y = if m <= 2 { y + 1 } else { y };

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        y, m, d, hour, minute, second, millis
    )
}

/// Sanitise a user-supplied query so it cannot inject FTS5 syntax.
///
/// Strategy: wrap every whitespace-separated token in double quotes so FTS5
/// treats them as literal phrase terms. Any embedded `"` inside a token is
/// doubled (`""`) which is the FTS5 escape for a literal quote character.
/// This preserves multi-word queries while neutralising operators like
/// `*`, `^`, `+`, `-`, `:`, `(`, `)`, `NEAR`, `NOT`, `AND`, `OR`.
fn sanitize_fts_query(query: &str) -> String {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed
        .split_whitespace()
        .map(|token| {
            let escaped = token.replace('"', "\"\"");
            format!("\"{}\"", escaped)
        })
        .collect::<Vec<_>>()
        .join(" ")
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
        let fetched_at = format_rfc3339_millis(SystemTime::now());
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
pub fn ingest(docs: &[LocalDoc], db_path: &str) -> Result<usize, LocalDocError> {
    if docs.is_empty() {
        return Ok(0);
    }
    let mut conn = rusqlite::Connection::open(db_path)?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    let tx = conn.transaction()?;
    let mut stmt = tx.prepare_cached(
        "INSERT OR REPLACE INTO local_docs (source, doc_version, url, title, body, fetched_at, content_hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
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
        ])?;
        inserted += 1;
    }
    drop(stmt);
    tx.commit()?;
    Ok(inserted)
}

/// Search the local docs FTS index. Returns matching `LocalDoc`s ordered by
/// BM25 rank. Empty query returns nothing.
pub fn search(db_path: &str, query: &str, limit: usize) -> Result<Vec<LocalDoc>, LocalDocError> {
    let safe_query = sanitize_fts_query(query);
    if safe_query.is_empty() {
        return Ok(Vec::new());
    }
    let conn = rusqlite::Connection::open(db_path)?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    let sql = "SELECT d.source, d.doc_version, d.url, d.title, d.body, d.fetched_at, d.content_hash
               FROM local_docs_fts f
               JOIN local_docs d ON d.id = f.rowid
               WHERE local_docs_fts MATCH ?1
               ORDER BY bm25(local_docs_fts)
               LIMIT ?2";
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(rusqlite::params![safe_query, limit as i64], |row| {
        Ok(LocalDoc {
            source: row.get(0)?,
            doc_version: row.get(1)?,
            url: row.get(2)?,
            title: row.get(3)?,
            body: row.get(4)?,
            fetched_at: row.get(5)?,
            content_hash: row.get(6)?,
        })
    })?;
    let mut out = Vec::with_capacity(limit);
    for r in rows {
        out.push(r?);
    }
    Ok(out)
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
    fn fetched_at_is_valid_rfc3339() {
        let doc = LocalDoc::new("src", "u", "t", "body", None);
        // Must end with 'Z' and contain milliseconds.
        assert!(doc.fetched_at.ends_with('Z'), "got {}", doc.fetched_at);
        assert!(doc.fetched_at.contains('.'), "got {}", doc.fetched_at);
        // Length of YYYY-MM-DDTHH:MM:SS.mmmZ = 24
        assert_eq!(doc.fetched_at.len(), 24, "got {}", doc.fetched_at);
    }

    #[test]
    fn sanitize_blocks_fts_operators() {
        let s = sanitize_fts_query("\" OR * --");
        // Every token should be quoted; no bare operators remain.
        assert!(s.starts_with('"'));
        assert!(!s.contains(" OR "));
        assert!(!s.contains(" * "));
    }

    #[test]
    fn sanitize_preserves_normal_words() {
        let s = sanitize_fts_query("array runtime spawn");
        assert_eq!(s, "\"array\" \"runtime\" \"spawn\"");
    }

    #[test]
    fn sanitize_empty_returns_empty() {
        assert_eq!(sanitize_fts_query("   "), "");
    }

    #[test]
    fn ingest_and_search_roundtrip() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let db = tmp.path().to_str().unwrap();
        // Initialise schema (normally done by Cache::init_db).
        let conn = rusqlite::Connection::open(db).unwrap();
        conn.execute_batch(include_str!("../schema/local_docs.sql"))
            .unwrap();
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

    #[test]
    fn search_with_malicious_query_does_not_error() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let db = tmp.path().to_str().unwrap();
        let conn = rusqlite::Connection::open(db).unwrap();
        conn.execute_batch(include_str!("../schema/local_docs.sql"))
            .unwrap();
        drop(conn);

        let docs = vec![LocalDoc::new("src", "u", "t", "hello world", None)];
        ingest(&docs, db).unwrap();

        // These would crash or leak errors without sanitisation.
        let malicious_queries = [
            "\" OR * --",
            "NEAR/0",
            "(((unbalanced",
            "column:test",
            "\"unclosed phrase",
            "",
            "   ",
        ];
        for q in &malicious_queries {
            let result = search(db, q, 10);
            assert!(result.is_ok(), "query {:?} failed: {:?}", q, result.err());
        }
    }

    #[test]
    fn ingest_empty_slice_returns_zero() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let db = tmp.path().to_str().unwrap();
        assert_eq!(ingest(&[], db).unwrap(), 0);
    }
}
