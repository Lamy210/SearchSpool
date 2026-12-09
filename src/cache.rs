use crate::model::SearchResult;
use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// BLAKE3 hex of length-prefixed components — no delimiter-collision keys.
pub fn hash_key(parts: &[&str]) -> String {
    let mut h = blake3::Hasher::new();
    for p in parts {
        h.update(&(p.len() as u64).to_le_bytes());
        h.update(p.as_bytes());
    }
    h.finalize().to_hex().to_string()
}

pub fn zstd_compress(data: &[u8]) -> Result<Vec<u8>> {
    Ok(zstd::encode_all(data, 3)?)
}
pub fn zstd_decompress(data: &[u8]) -> Result<Vec<u8>> {
    // Local-DB blobs are trusted-ish, but a corrupt/hostile DB file must
    // not expand unboundedly: cap decoded size (pages are <= ~2 MB source
    // text by construction; 16 MiB is generous headroom).
    use std::io::Read;
    let decoder = zstd::stream::Decoder::new(data)?;
    let mut out = Vec::new();
    decoder.take(16 * 1024 * 1024 + 1).read_to_end(&mut out)?;
    if out.len() > 16 * 1024 * 1024 {
        anyhow::bail!("cached blob expands beyond 16 MiB cap");
    }
    Ok(out)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CachedPage {
    pub url: String,
    pub canonical: String,
    pub title: String,
    pub text: String,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CacheStats {
    pub pages: i64,
    pub searches: i64,
    pub db_bytes: i64,
    pub expired_searches: i64,
}

pub struct SearchCache {
    db: Mutex<Connection>,
    // L1 values carry the DB expiry epoch secs: an L1 hit must never
    // outlive its DB row TTL (builder TTL is only an eviction horizon).
    l1_search: moka::sync::Cache<String, (std::sync::Arc<Vec<SearchResult>>, i64)>,
    l1_page: moka::sync::Cache<String, (std::sync::Arc<CachedPage>, i64)>,
}

impl SearchCache {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("create cache dir {}", dir.display()))?;
        let path = dir.join("searchspool.db");
        let conn = Connection::open(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS pages(
                canonical TEXT PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL,
                text_zstd BLOB NOT NULL, raw_hash BLOB NOT NULL,
                fetched_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS searches(
                query_key TEXT PRIMARY KEY, results_zstd BLOB NOT NULL,
                created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
             CREATE VIRTUAL TABLE IF NOT EXISTS pages_fts USING fts5(
                canonical UNINDEXED, title, text, tokenize='trigram');",
        )?;
        Ok(Self {
            db: Mutex::new(conn),
            // Weighed by approximate KiB so L1 is memory-bounded, not just
            // entry-bounded (512 huge pages must not mean 512 MB).
            l1_search: moka::sync::Cache::builder()
                .max_capacity(16 * 1024)
                .weigher(
                    |_k: &String, v: &(std::sync::Arc<Vec<SearchResult>>, i64)| -> u32 {
                        (v.0.iter()
                            .map(|r| r.title.len() + r.snippet.len() + r.url.len())
                            .sum::<usize>()
                            / 1024
                            + 1) as u32
                    },
                )
                .time_to_live(std::time::Duration::from_secs(300))
                .build(),
            l1_page: moka::sync::Cache::builder()
                .max_capacity(64 * 1024)
                .weigher(
                    |_k: &String, v: &(std::sync::Arc<CachedPage>, i64)| -> u32 {
                        (v.0.text.len() / 1024 + 1) as u32
                    },
                )
                .time_to_live(std::time::Duration::from_secs(300))
                .build(),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE pages(canonical TEXT PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL,
                text_zstd BLOB NOT NULL, raw_hash BLOB NOT NULL, fetched_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
             CREATE TABLE searches(query_key TEXT PRIMARY KEY, results_zstd BLOB NOT NULL, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
             CREATE VIRTUAL TABLE pages_fts USING fts5(canonical UNINDEXED, title, text, tokenize='trigram');",
        )?;
        Ok(Self {
            db: Mutex::new(conn),
            l1_search: moka::sync::Cache::builder()
                .max_capacity(16 * 1024)
                .weigher(
                    |_k: &String, v: &(std::sync::Arc<Vec<SearchResult>>, i64)| -> u32 {
                        (v.0.iter()
                            .map(|r| r.title.len() + r.snippet.len() + r.url.len())
                            .sum::<usize>()
                            / 1024
                            + 1) as u32
                    },
                )
                .build(),
            l1_page: moka::sync::Cache::builder()
                .max_capacity(64 * 1024)
                .weigher(
                    |_k: &String, v: &(std::sync::Arc<CachedPage>, i64)| -> u32 {
                        (v.0.text.len() / 1024 + 1) as u32
                    },
                )
                .build(),
        })
    }

    pub fn get_search(&self, key: &str) -> Option<std::sync::Arc<Vec<SearchResult>>> {
        if let Some((v, exp)) = self.l1_search.get(key) {
            if exp > now_secs() {
                return Some(v);
            }
            self.l1_search.invalidate(key);
        }
        // Hold the DB lock only to fetch the row; decompress/parse unlocked.
        let (blob, expires_at) = {
            let conn = self.db.lock().ok()?;
            conn.query_row(
                "SELECT results_zstd, expires_at FROM searches WHERE query_key=?1 AND expires_at>?2",
                params![key, now_secs()],
                |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?)),
            )
            .ok()?
        };
        let raw = zstd_decompress(&blob).ok()?;
        let v: Vec<SearchResult> = serde_json::from_slice(&raw).ok()?;
        let arc = std::sync::Arc::new(v);
        self.l1_search
            .insert(key.to_string(), (arc.clone(), expires_at));
        Some(arc)
    }

    pub fn put_search(&self, key: &str, results: &[SearchResult], ttl_secs: i64) {
        let arc = std::sync::Arc::new(results.to_vec());
        self.l1_search
            .insert(key.to_string(), (arc, now_secs() + ttl_secs));
        let Ok(raw) = serde_json::to_vec(results) else {
            return;
        };
        let Ok(comp) = zstd_compress(&raw) else {
            return;
        };
        let Ok(conn) = self.db.lock() else { return };
        let now = now_secs();
        let _ = conn.execute(
            "INSERT OR REPLACE INTO searches(query_key,results_zstd,created_at,expires_at) VALUES(?1,?2,?3,?4)",
            params![key, comp, now, now + ttl_secs],
        );
    }

    pub fn get_page(&self, canonical: &str) -> Option<std::sync::Arc<CachedPage>> {
        if let Some((v, exp)) = self.l1_page.get(canonical) {
            if exp > now_secs() {
                return Some(v);
            }
            self.l1_page.invalidate(canonical);
        }
        let (url, title, blob, fetched_at, expires_at) = {
            let conn = self.db.lock().ok()?;
            conn.query_row(
                "SELECT url,title,text_zstd,fetched_at,expires_at FROM pages WHERE canonical=?1 AND expires_at>?2",
                params![canonical, now_secs()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Vec<u8>>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                    ))
                },
            )
            .ok()?
        };
        let text = String::from_utf8(zstd_decompress(&blob).ok()?).ok()?;
        let page = std::sync::Arc::new(CachedPage {
            url,
            canonical: canonical.to_string(),
            title,
            text,
            fetched_at,
        });
        self.l1_page
            .insert(canonical.to_string(), (page.clone(), expires_at));
        Some(page)
    }

    /// Store a fetched+extracted page. Identical raw content (BLAKE3) is a
    /// no-op beyond refreshing timestamps — cheap dedup across URLs.
    pub fn put_page(
        &self,
        url: &str,
        canonical: &str,
        title: &str,
        text: &str,
        raw: &[u8],
        ttl_secs: i64,
    ) {
        let raw_hash = blake3::hash(raw).as_bytes().to_vec();
        let Ok(comp) = zstd_compress(text.as_bytes()) else {
            return;
        };
        let now = now_secs();
        if let Ok(conn) = self.db.lock() {
            let same: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM pages WHERE canonical=?1 AND raw_hash=?2)",
                    params![canonical, raw_hash],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if same {
                let _ = conn.execute(
                    "UPDATE pages SET fetched_at=?1, expires_at=?2 WHERE canonical=?3",
                    params![now, now + ttl_secs, canonical],
                );
                return;
            }
            let _ = conn.execute(
                "INSERT OR REPLACE INTO pages(canonical,url,title,text_zstd,raw_hash,fetched_at,expires_at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![canonical, url, title, comp, raw_hash, now, now + ttl_secs],
            );
            let _ = conn.execute(
                "DELETE FROM pages_fts WHERE canonical=?1",
                params![canonical],
            );
            let _ = conn.execute(
                "INSERT INTO pages_fts(canonical,title,text) VALUES(?1,?2,?3)",
                params![canonical, title, text],
            );
        }
        self.l1_page.insert(
            canonical.to_string(),
            (
                std::sync::Arc::new(CachedPage {
                    url: url.to_string(),
                    canonical: canonical.to_string(),
                    title: title.to_string(),
                    text: text.to_string(),
                    fetched_at: now,
                }),
                now + ttl_secs,
            ),
        );
    }

    /// Local full-text search over cached pages (FTS5 trigram; ordered by BM25).
    /// Returns canonical URLs, best first.
    pub fn search_pages(&self, query: &str, limit: usize) -> Vec<String> {
        let terms: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.chars().count() >= 2)
            .map(|t| format!("\"{}\"", t.replace('"', "")))
            .collect();
        if terms.is_empty() {
            return vec![];
        }
        let expr = terms.join(" OR ");
        let conn = match self.db.lock() {
            Ok(c) => c,
            Err(_) => return vec![],
        };
        let mut stmt = match conn.prepare("SELECT canonical FROM pages_fts WHERE pages_fts MATCH ?1 ORDER BY bm25(pages_fts) LIMIT ?2") { Ok(s) => s, Err(_) => return vec![] };
        let rows = stmt.query_map(params![expr, limit as i64], |r| r.get::<_, String>(0));
        match rows {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(_) => vec![],
        }
    }

    pub fn stats(&self) -> CacheStats {
        let conn = self.db.lock().ok();
        let get_i64 = |sql: &str| -> i64 {
            conn.as_ref()
                .and_then(|c| c.query_row(sql, [], |r| r.get(0)).ok())
                .unwrap_or(0)
        };
        let pages = get_i64("SELECT COUNT(*) FROM pages");
        let searches = get_i64("SELECT COUNT(*) FROM searches");
        let expired = get_i64(&format!(
            "SELECT COUNT(*) FROM searches WHERE expires_at<={}",
            now_secs()
        ));
        let page_count = get_i64("PRAGMA page_count");
        let page_size = get_i64("PRAGMA page_size");
        CacheStats {
            pages,
            searches,
            db_bytes: page_count * page_size,
            expired_searches: expired,
        }
    }

    pub fn clear_expired(&self) {
        if let Ok(conn) = self.db.lock() {
            let now = now_secs();
            // FTS rows for expired pages must go too, or pruned pages stay searchable.
            let _ = conn.execute(
                "DELETE FROM pages_fts WHERE canonical IN (SELECT canonical FROM pages WHERE expires_at<=?1)",
                params![now],
            );
            let _ = conn.execute("DELETE FROM searches WHERE expires_at<=?1", params![now]);
            let _ = conn.execute("DELETE FROM pages WHERE expires_at<=?1", params![now]);
        }
        self.l1_search.invalidate_all();
        self.l1_page.invalidate_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SearchResult;
    #[test]
    fn search_roundtrip_and_fts() {
        let c = SearchCache::open_in_memory().unwrap();
        let key = hash_key(&["rust", "en", "general", "8"]);
        let results = vec![SearchResult::new(
            "https://example.com/rust",
            "Rust",
            "async guide",
            "test",
        )];
        c.put_search(&key, &results, 3600);
        assert_eq!(c.get_search(&key).unwrap().len(), 1);
        assert!(c.get_search("nope").is_none());
        let canon = crate::urlutil::canonicalize("https://example.com/rust?x=1");
        c.put_page(
            "https://example.com/rust?x=1",
            &canon,
            "Rust async",
            "tokio async runtime networking performance",
            b"<html>rust</html>",
            3600,
        );
        let got = c.get_page(&canon).unwrap();
        assert!(got.text.contains("tokio"));
        let hits = c.search_pages("tokio async", 5);
        assert!(hits.contains(&canon), "fts hits: {hits:?}");
        assert_eq!(c.stats().pages, 1);
    }
    #[test]
    fn hash_key_no_delimiter_collision() {
        assert_ne!(hash_key(&["ab", "c"]), hash_key(&["a", "bc"]));
    }
}
