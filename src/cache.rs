use crate::model::SearchResult;
use anyhow::{Context, Result};
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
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
    pub expires_at: i64,
    /// Conditional-GET validators stored with the page.
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Provider/fetch fingerprint: where this cached copy came from
    /// ("web_fetch" today; kept separate from the dedup key below).
    pub provider: String,
    /// Security-policy fingerprint at fetch time; mismatched rows are
    /// never served (see policy_fingerprint). Empty = legacy (refused).
    pub policy_fp: String,
    pub vary: Option<String>,
    /// Origin demanded revalidation before reuse once stale
    /// (`no-cache` / `must-revalidate` / `proxy-revalidate`): such rows
    /// are NEVER eligible for stale-if-error serving (ADR-0014).
    pub must_revalidate: bool,
    /// Blake3 hash of the raw fetched content (hex-encoded). Used for
    /// deduplication and provenance tracking; exposed via SearchResult.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_hash_hex: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CacheStats {
    pub pages: i64,
    pub searches: i64,
    /// Physical DB file pages (incl. freelist).
    pub db_bytes: i64,
    /// In-use bytes (excludes freelist) — the capacity-relevant number.
    pub live_bytes: i64,
    pub wal_bytes: i64,
    pub expired_searches: i64,
    pub search_l1_hits: u64,
    pub search_l2_hits: u64,
    pub page_l1_hits: u64,
    pub page_l2_hits: u64,
}

pub struct SearchCache {
    db: Mutex<Connection>,
    db_path: Option<PathBuf>,
    puts_since_evict_check: std::sync::atomic::AtomicU64,
    search_l1_hits: std::sync::atomic::AtomicU64,
    search_l2_hits: std::sync::atomic::AtomicU64,
    page_l1_hits: std::sync::atomic::AtomicU64,
    page_l2_hits: std::sync::atomic::AtomicU64,
    // L1 values carry the DB expiry epoch secs: an L1 hit must never
    // outlive its DB row TTL (builder TTL is only an eviction horizon).
    l1_search: moka::sync::Cache<String, (std::sync::Arc<Vec<SearchResult>>, i64)>,
    l1_page: moka::sync::Cache<String, (std::sync::Arc<CachedPage>, i64)>,
}

/// Additive schema migration for pages(): etag/last_modified/provider
/// columns on databases created by older builds. Idempotent.
fn migrate_pages_schema(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(pages)")?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .collect();
    drop(stmt);
    for (name, ddl) in [
        ("etag", "ALTER TABLE pages ADD COLUMN etag TEXT"),
        (
            "last_modified",
            "ALTER TABLE pages ADD COLUMN last_modified TEXT",
        ),
        (
            "provider",
            "ALTER TABLE pages ADD COLUMN provider TEXT NOT NULL DEFAULT 'web_fetch'",
        ),
        (
            "policy_fp",
            "ALTER TABLE pages ADD COLUMN policy_fp TEXT NOT NULL DEFAULT ''",
        ),
        ("vary", "ALTER TABLE pages ADD COLUMN vary TEXT"),
        (
            "must_revalidate",
            "ALTER TABLE pages ADD COLUMN must_revalidate INTEGER NOT NULL DEFAULT 0",
        ),
    ] {
        if !cols.iter().any(|c| c == name) {
            conn.execute(ddl, [])?;
        }
    }
    Ok(())
}

/// Parameters for put_page_full (avoids a 10-argument signature).
pub struct PagePut<'a> {
    pub url: &'a str,
    pub canonical: &'a str,
    pub title: &'a str,
    pub text: &'a str,
    pub raw: &'a [u8],
    pub ttl_secs: i64,
    pub etag: Option<&'a str>,
    pub last_modified: Option<&'a str>,
    pub provider: &'a str,
    pub policy_fp: &'a str,
    pub vary: Option<&'a str>,
    pub must_revalidate: bool,
}

type PageRow = (
    String,
    String,
    Vec<u8>,
    i64,
    i64,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<String>,
    i64,
    Vec<u8>,
);

/// Fingerprint of the fetch security posture. Pages stamped with a
/// different fingerprint came from a laxer/different policy era and must
/// not be reused (external review P0: cached sensitive data must not
/// leak into later, stricter configurations).
pub fn policy_fingerprint(cfg: &crate::config::Config) -> String {
    hash_key(&[
        &cfg.allow_private_addrs.to_string(),
        &cfg.respect_robots.to_string(),
        // Tor mode is a different trust/egress posture: pages fetched
        // via Tor must never serve on the clearnet path and vice versa.
        cfg.tor_socks5h.as_deref().unwrap_or(""),
        "policy-v1",
    ])
}

/// Split page text into paragraph-packed index chunks (change 012):
/// <=2000 chars each, <=64 chunks. Section-level rows sharpen BM25 on
/// long pages vs one whole-page row. Char-boundary safe (CJK included).
pub fn chunk_text(text: &str) -> Vec<String> {
    const MAX_CHUNK: usize = 2000;
    const MAX_CHUNKS: usize = 64;
    let mut chunks: Vec<String> = Vec::new();
    let mut cur = String::new();
    let push_cur = |cur: &mut String, chunks: &mut Vec<String>| {
        if !cur.is_empty() {
            chunks.push(std::mem::take(cur));
        }
    };
    for para in text.split("\n\n") {
        let para = para.trim();
        if para.is_empty() {
            continue;
        }
        // Hard-split oversized paragraphs at char boundaries.
        let mut rest = para;
        while !rest.is_empty() {
            let room = MAX_CHUNK - cur.chars().count().saturating_add(2);
            if room == 0 {
                push_cur(&mut cur, &mut chunks);
                if chunks.len() >= MAX_CHUNKS {
                    return chunks;
                }
                continue;
            }
            let take: String = rest.chars().take(room).collect();
            let take_len = take.chars().count();
            if !cur.is_empty() {
                cur.push_str("\n\n");
            }
            cur.push_str(&take);
            rest = &rest[rest
                .char_indices()
                .nth(take_len)
                .map(|(i, _)| i)
                .unwrap_or(rest.len())..];
            if !rest.is_empty() {
                push_cur(&mut cur, &mut chunks);
                if chunks.len() >= MAX_CHUNKS {
                    return chunks;
                }
            }
        }
    }
    push_cur(&mut cur, &mut chunks);
    chunks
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
                canonical UNINDEXED, title, text, tokenize='trigram');
             CREATE TABLE IF NOT EXISTS aliases(
                requested TEXT PRIMARY KEY, final TEXT NOT NULL, updated_at INTEGER NOT NULL);",
        )?;
        migrate_pages_schema(&conn)?;
        Ok(Self {
            db: Mutex::new(conn),
            db_path: Some(path.clone()),
            puts_since_evict_check: std::sync::atomic::AtomicU64::new(0),
            search_l1_hits: std::sync::atomic::AtomicU64::new(0),
            search_l2_hits: std::sync::atomic::AtomicU64::new(0),
            page_l1_hits: std::sync::atomic::AtomicU64::new(0),
            page_l2_hits: std::sync::atomic::AtomicU64::new(0),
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
                text_zstd BLOB NOT NULL, raw_hash BLOB NOT NULL, fetched_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, etag TEXT, last_modified TEXT, provider TEXT NOT NULL DEFAULT 'web_fetch', policy_fp TEXT NOT NULL DEFAULT '', vary TEXT, must_revalidate INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE searches(query_key TEXT PRIMARY KEY, results_zstd BLOB NOT NULL, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
             CREATE VIRTUAL TABLE pages_fts USING fts5(canonical UNINDEXED, title, text, tokenize='trigram'); CREATE TABLE aliases(requested TEXT PRIMARY KEY, final TEXT NOT NULL, updated_at INTEGER NOT NULL);",
        )?;
        Ok(Self {
            db: Mutex::new(conn),
            db_path: None,
            puts_since_evict_check: std::sync::atomic::AtomicU64::new(0),
            search_l1_hits: std::sync::atomic::AtomicU64::new(0),
            search_l2_hits: std::sync::atomic::AtomicU64::new(0),
            page_l1_hits: std::sync::atomic::AtomicU64::new(0),
            page_l2_hits: std::sync::atomic::AtomicU64::new(0),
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
                self.search_l1_hits.fetch_add(1, Ordering::Relaxed);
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
        self.search_l2_hits.fetch_add(1, Ordering::Relaxed);
        let arc = std::sync::Arc::new(v);
        self.l1_search
            .insert(key.to_string(), (arc.clone(), expires_at));
        Some(arc)
    }

    /// Fetch a search entry INCLUDING expired rows (stale-if-error).
    /// The key already encodes policy+provider fingerprints, so a hit
    /// here is same-posture by construction. Returns (results, created_at).
    pub fn get_search_any(&self, key: &str) -> Option<(std::sync::Arc<Vec<SearchResult>>, i64)> {
        let conn = self.db.lock().ok()?;
        let (blob, created_at) = conn
            .query_row(
                "SELECT results_zstd, created_at FROM searches WHERE query_key=?1",
                params![key],
                |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?)),
            )
            .ok()?;
        drop(conn);
        let raw = zstd_decompress(&blob).ok()?;
        let v: Vec<SearchResult> = serde_json::from_slice(&raw).ok()?;
        Some((std::sync::Arc::new(v), created_at))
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
        if let Err(e) = conn.execute(
            "INSERT OR REPLACE INTO searches(query_key,results_zstd,created_at,expires_at) VALUES(?1,?2,?3,?4)",
            params![key, comp, now, now + ttl_secs],
        ) {
            tracing::warn!("search cache write failed: {e}");
        }
    }

    fn row_to_page(&self, canonical: &str, row: PageRow) -> Option<std::sync::Arc<CachedPage>> {
        let (
            url,
            title,
            blob,
            fetched_at,
            expires_at,
            etag,
            last_modified,
            provider,
            policy_fp,
            vary,
            must_revalidate,
            raw_hash,
        ) = row;
        let text = String::from_utf8(zstd_decompress(&blob).ok()?).ok()?;
        let raw_hash_hex = if raw_hash.is_empty() {
            None
        } else {
            Some(hex::encode(&raw_hash))
        };
        Some(std::sync::Arc::new(CachedPage {
            url,
            canonical: canonical.to_string(),
            title,
            text,
            fetched_at,
            expires_at,
            etag,
            last_modified,
            provider,
            policy_fp,
            vary,
            must_revalidate: must_revalidate != 0,
            raw_hash_hex,
        }))
    }

    fn query_page_row(
        &self,
        canonical: &str,
        only_fresh: bool,
    ) -> Option<std::sync::Arc<CachedPage>> {
        let row = {
            let conn = self.db.lock().ok()?;
            let sql = if only_fresh {
                "SELECT url,title,text_zstd,fetched_at,expires_at,etag,last_modified,provider,policy_fp,vary,must_revalidate,raw_hash FROM pages WHERE canonical=?1 AND expires_at>?2"
            } else {
                "SELECT url,title,text_zstd,fetched_at,expires_at,etag,last_modified,provider,policy_fp,vary,must_revalidate,raw_hash FROM pages WHERE canonical=?1"
            };
            let get = |r: &rusqlite::Row| -> rusqlite::Result<PageRow> {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get::<_, Option<String>>(7)?
                        .unwrap_or_else(|| "web_fetch".to_string()),
                    r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                    r.get(9)?,
                    r.get::<_, i64>(10).unwrap_or(0),
                    r.get::<_, Vec<u8>>(11).unwrap_or_default(),
                ))
            };
            if only_fresh {
                conn.query_row(sql, params![canonical, now_secs()], get)
                    .ok()?
            } else {
                conn.query_row(sql, params![canonical], get).ok()?
            }
        };
        self.row_to_page(canonical, row)
    }

    pub fn get_page(&self, canonical: &str) -> Option<std::sync::Arc<CachedPage>> {
        if let Some((v, exp)) = self.l1_page.get(canonical) {
            if exp > now_secs() {
                self.page_l1_hits.fetch_add(1, Ordering::Relaxed);
                return Some(v);
            }
            self.l1_page.invalidate(canonical);
        }
        let page = self.query_page_row(canonical, true)?;
        self.page_l2_hits.fetch_add(1, Ordering::Relaxed);
        self.l1_page
            .insert(canonical.to_string(), (page.clone(), page.expires_at));
        Some(page)
    }

    /// Fetch a page row INCLUDING expired rows (for conditional revalidation
    /// with stored ETag/Last-Modified). DB is authoritative here.
    pub fn get_page_any(&self, canonical: &str) -> Option<std::sync::Arc<CachedPage>> {
        // L1 first (even expired tuples: callers check expires_at and use
        // validators for revalidation) — avoids SQLite+zstd per fetch
        // when the page is already memory-resident (P1 L1 utilisation).
        if let Some((v, _)) = self.l1_page.get(canonical) {
            self.page_l1_hits.fetch_add(1, Ordering::Relaxed);
            return Some(v);
        }
        let page = self.query_page_row(canonical, false)?;
        self.page_l2_hits.fetch_add(1, Ordering::Relaxed);
        self.l1_page
            .insert(canonical.to_string(), (page.clone(), page.expires_at));
        Some(page)
    }

    /// Persist the origin's revalidation demand after a 304 (the 304's
    /// Cache-Control may add/remove must-revalidate semantics for the
    /// stored copy). L1 is refreshed by the following touch_page.
    pub fn set_must_revalidate(&self, canonical: &str, must_revalidate: bool) {
        if let Ok(conn) = self.db.lock() {
            let _ = conn.execute(
                "UPDATE pages SET must_revalidate=?1 WHERE canonical=?2",
                params![i64::from(must_revalidate), canonical],
            );
        }
    }

    /// Update stored validators after a 304 that carried new ones.
    pub fn update_validators(
        &self,
        canonical: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        vary: Option<&str>,
    ) {
        if etag.is_none() && last_modified.is_none() && vary.is_none() {
            return;
        }
        if let Ok(conn) = self.db.lock() {
            let _ = conn.execute(
                "UPDATE pages SET etag=COALESCE(?2,etag), last_modified=COALESCE(?3,last_modified), vary=COALESCE(?4,vary) WHERE canonical=?1",
                params![canonical, etag, last_modified, vary],
            );
        }
    }

    /// Refresh expiry after a 304 revalidation (and refresh L1 tuple).
    pub fn touch_page(&self, canonical: &str, ttl_secs: i64) {
        let now = now_secs();
        if let Ok(conn) = self.db.lock() {
            let _ = conn.execute(
                "UPDATE pages SET expires_at=?1 WHERE canonical=?2",
                params![now + ttl_secs, canonical],
            );
        }
        // Refresh the L1 Arc from DB so its expires_at field is not stale.
        if let Some(fresh) = self.query_page_row(canonical, false) {
            self.l1_page
                .insert(canonical.to_string(), (fresh, now + ttl_secs));
        }
    }

    /// Remove a page row + FTS entry + L1 (integrity/policy eviction).
    pub fn evict_page(&self, canonical: &str) {
        if let Ok(conn) = self.db.lock() {
            let _ = conn.execute(
                "DELETE FROM pages_fts WHERE canonical=?1",
                params![canonical],
            );
            let _ = conn.execute("DELETE FROM pages WHERE canonical=?1", params![canonical]);
            let _ = conn.execute("DELETE FROM aliases WHERE final=?1", params![canonical]);
        }
        self.l1_page.invalidate(canonical);
    }

    /// Redirect alias: requested canonical -> final canonical page key.
    pub fn get_alias(&self, requested: &str) -> Option<String> {
        let conn = self.db.lock().ok()?;
        conn.query_row(
            "SELECT final FROM aliases WHERE requested=?1",
            params![requested],
            |r| r.get(0),
        )
        .ok()
    }

    pub fn delete_alias(&self, requested: &str) {
        if let Ok(conn) = self.db.lock() {
            let _ = conn.execute("DELETE FROM aliases WHERE requested=?1", params![requested]);
        }
    }

    pub fn put_alias(&self, requested: &str, final_c: &str) {
        if let Ok(conn) = self.db.lock() {
            let _ = conn.execute(
                "INSERT OR REPLACE INTO aliases(requested,final,updated_at) VALUES(?1,?2,?3)",
                params![requested, final_c, now_secs()],
            );
        }
    }

    /// Query the Blake3 content hash of a cached page by canonical URL.
    /// Returns the lowercase hex-encoded hash, or None if no fresh page exists.
    pub fn get_content_hash(&self, canonical: &str) -> Option<String> {
        // Check L1 first to avoid a DB query when the page is memory-resident.
        if let Some((page, exp)) = self.l1_page.get(canonical) {
            if exp > now_secs() {
                // L1 CachedPage doesn't carry raw_hash; fall through to DB
                // only if we actually need the hash. But we can avoid the DB
                // round-trip for pages that aren't cached at all.
                let _ = page; // used only for existence check above
            }
        }
        let conn = self.db.lock().ok()?;
        let hash_bytes: Vec<u8> = conn
            .query_row(
                "SELECT raw_hash FROM pages WHERE canonical=?1 AND expires_at>?2",
                params![canonical, now_secs()],
                |r| r.get(0),
            )
            .ok()?;
        // Convert bytes to lowercase hex without pulling in the `hex` crate.
        let hex_str: String = hash_bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Some(hex_str)
    }

    /// Drop only the L1 entry (benchmark cold-path measurement).
    pub fn invalidate_page_l1(&self, canonical: &str) {
        self.l1_page.invalidate(canonical);
    }

    /// Live (in-use) bytes excluding freelist pages. DELETE does not shrink
    /// page_count (auto_vacuum is off), so capacity decisions must use live
    /// bytes — otherwise eviction would remove everything before the
    /// reported size moves.
    fn db_live_bytes(&self) -> i64 {
        let Ok(conn) = self.db.lock() else { return 0 };
        let pc: i64 = conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap_or(0);
        let fl: i64 = conn
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))
            .unwrap_or(0);
        let ps: i64 = conn
            .query_row("PRAGMA page_size", [], |r| r.get(0))
            .unwrap_or(0);
        (pc - fl).max(0) * ps
    }

    /// Throttled capacity enforcement (checked every 32 puts).
    pub fn enforce_capacity(&self, max_bytes: i64) {
        if max_bytes <= 0 {
            return;
        }
        let n = self
            .puts_since_evict_check
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        if !n.is_multiple_of(32) {
            return;
        }
        self.enforce_capacity_now(max_bytes);
    }

    /// Evict oldest pages/searches (with their FTS rows) until live bytes are
    /// within `max_bytes` (file may remain larger in freelist pages) or nothing remains to evict.
    pub fn enforce_capacity_now(&self, max_bytes: i64) {
        if max_bytes <= 0 {
            return;
        }
        for _ in 0..32 {
            if self.db_live_bytes() <= max_bytes {
                return;
            }
            let evicted_pages: Vec<String> = {
                let Ok(mut conn) = self.db.lock() else { return };
                let Ok(tx) = conn.transaction() else { return };
                let cans: Vec<String> = {
                    let mut stmt = match tx
                        .prepare("SELECT canonical FROM pages ORDER BY fetched_at ASC LIMIT 100")
                    {
                        Ok(s) => s,
                        Err(_) => return,
                    };
                    let mut out: Vec<String> = Vec::new();
                    if let Ok(mut rows) = stmt.query([]) {
                        while let Ok(Some(row)) = rows.next() {
                            if let Ok(c) = row.get::<_, String>(0) {
                                out.push(c);
                            }
                        }
                    }
                    out
                };
                for c in &cans {
                    let _ = tx.execute("DELETE FROM pages_fts WHERE canonical=?1", params![c]);
                    let _ = tx.execute("DELETE FROM pages WHERE canonical=?1", params![c]);
                }
                let _ = tx.execute(
                    "DELETE FROM searches WHERE query_key IN (SELECT query_key FROM searches ORDER BY created_at ASC LIMIT 100)",
                    [],
                );
                let _ = tx.execute(
                    "DELETE FROM aliases WHERE final NOT IN (SELECT canonical FROM pages)",
                    [],
                );
                if let Err(e) = tx.commit() {
                    tracing::warn!("page cache transaction commit failed: {e}");
                }
                cans
            };
            for c in &evicted_pages {
                self.l1_page.invalidate(c);
            }
            if evicted_pages.is_empty() {
                // No pages left; searches were trimmed above — loop rechecks size.
                if self.db_live_bytes() > max_bytes {
                    if let Ok(conn) = self.db.lock() {
                        let _ = conn.execute("DELETE FROM searches", []);
                    }
                }
                return;
            }
        }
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
        self.put_page_full(&PagePut {
            url,
            canonical,
            title,
            text,
            raw,
            ttl_secs,
            etag: None,
            last_modified: None,
            provider: "web_fetch",
            policy_fp: "", // legacy wrapper: engine passes the real fingerprint
            vary: None,
            must_revalidate: false,
        });
    }

    pub fn put_page_full(&self, page: &PagePut<'_>) {
        let (
            url,
            canonical,
            title,
            text,
            raw,
            ttl_secs,
            etag,
            last_modified,
            provider,
            policy_fp,
            vary,
            must_revalidate,
        ) = (
            page.url,
            page.canonical,
            page.title,
            page.text,
            page.raw,
            page.ttl_secs,
            page.etag,
            page.last_modified,
            page.provider,
            page.policy_fp,
            page.vary,
            page.must_revalidate,
        );
        let raw_hash = blake3::hash(raw).as_bytes().to_vec();
        let Ok(comp) = zstd_compress(text.as_bytes()) else {
            return;
        };
        let now = now_secs();
        if let Ok(mut conn) = self.db.lock() {
            let same: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM pages WHERE canonical=?1 AND raw_hash=?2)",
                    params![canonical, raw_hash],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if same {
                // UPDATE + FTS re-chunk in ONE transaction (review
                // MEDIUM-1'): identical-content re-puts must migrate
                // legacy whole-page rows to chunked rows atomically —
                // a crash mid-rechunk must not leave the page unindexed.
                let fts_title: String = title.chars().take(500).collect();
                let chunks = chunk_text(text);
                if chunks.len() >= 64 {
                    tracing::warn!(
                        "page index truncated at 64 chunks for {canonical}; tail unindexed"
                    );
                }
                let chunks = if chunks.is_empty() {
                    vec![String::new()]
                } else {
                    chunks
                };
                match conn.transaction() {
                    Ok(tx) => {
                        let upd = tx.execute(
                            "UPDATE pages SET fetched_at=?1, expires_at=?2, etag=COALESCE(?4,etag), last_modified=COALESCE(?5,last_modified), provider=?6, policy_fp=?7, vary=COALESCE(?8,vary), must_revalidate=?9 WHERE canonical=?3",
                            params![now, now + ttl_secs, canonical, etag, last_modified, provider, policy_fp, vary, i64::from(must_revalidate)],
                        );
                        let del = tx.execute(
                            "DELETE FROM pages_fts WHERE canonical=?1",
                            params![canonical],
                        );
                        let mut ins_ok = upd.is_ok() && del.is_ok();
                        if ins_ok {
                            for chunk in &chunks {
                                if tx
                                    .execute(
                                        "INSERT INTO pages_fts(canonical,title,text) VALUES(?1,?2,?3)",
                                        params![canonical, fts_title, chunk],
                                    )
                                    .is_err()
                                {
                                    ins_ok = false;
                                    break;
                                }
                            }
                        }
                        if ins_ok {
                            if let Err(e) = tx.commit() {
                                tracing::warn!("page cache same-hash tx commit failed: {e}");
                            }
                        } else {
                            let _ = tx.rollback();
                        }
                    }
                    Err(e) => {
                        tracing::warn!("page cache same-hash tx begin failed: {e}");
                    }
                }
                // Release the DB lock BEFORE re-reading the row (the mutex
                // is not reentrant — querying under the held lock deadlocks).
                drop(conn);
                if let Some(fresh) = self.query_page_row(canonical, false) {
                    self.l1_page
                        .insert(canonical.to_string(), (fresh, now + ttl_secs));
                }
                return;
            }
            // Page row + FTS update atomically (a crash must not leave an
            // FTS entry pointing at a missing/replaced page).
            let tx = match conn.transaction() {
                Ok(tx) => tx,
                Err(e) => {
                    tracing::warn!("page cache transaction begin failed: {e}");
                    return; // skip L1: nothing was written
                }
            };
            {
                let tx = tx;
                let mut failed = false;
                if let Err(e) = tx.execute(
                    "INSERT OR REPLACE INTO pages(canonical,url,title,text_zstd,raw_hash,fetched_at,expires_at,etag,last_modified,provider,policy_fp,vary,must_revalidate) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                    params![canonical, url, title, comp, raw_hash, now, now + ttl_secs, etag, last_modified, provider, policy_fp, vary, i64::from(must_revalidate)],
                ) {
                    tracing::warn!("page cache INSERT failed: {e}");
                    failed = true;
                }
                if let Err(e) = tx.execute(
                    "DELETE FROM pages_fts WHERE canonical=?1",
                    params![canonical],
                ) {
                    tracing::warn!("page cache FTS delete failed: {e}");
                    failed = true;
                }
                // Section-level FTS rows (change 012): one row per chunk
                // (title repeated so BM25F title weight applies per chunk;
                // title capped against index amplification from poisoned
                // pages). Empty text still gets a title-only row.
                let fts_title: String = title.chars().take(500).collect();
                let chunks = chunk_text(text);
                if chunks.len() >= 64 {
                    tracing::warn!(
                        "page index truncated at 64 chunks for {canonical}; tail unindexed"
                    );
                }
                let chunks = if chunks.is_empty() {
                    vec![String::new()]
                } else {
                    chunks
                };
                for chunk in chunks {
                    if let Err(e) = tx.execute(
                        "INSERT INTO pages_fts(canonical,title,text) VALUES(?1,?2,?3)",
                        params![canonical, fts_title, chunk],
                    ) {
                        tracing::warn!("page cache FTS insert failed: {e}");
                        failed = true;
                        break;
                    }
                }
                if failed {
                    let _ = tx.rollback();
                    return;
                }
                if let Err(e) = tx.commit() {
                    tracing::warn!("page cache transaction commit failed: {e}");
                    return; // skip L1: DB does not have this page (LOW-1)
                }
            }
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
                    expires_at: now + ttl_secs,
                    etag: etag.map(|s| s.to_string()),
                    last_modified: last_modified.map(|s| s.to_string()),
                    provider: provider.to_string(),
                    policy_fp: policy_fp.to_string(),
                    vary: vary.map(|s| s.to_string()),
                    must_revalidate,
                    // L1 must carry the same provenance hash as the DB row:
                    // recompute from the raw bytes so a fresh put → get hit
                    // exposes raw_hash_hex identically to an L2 read.
                    raw_hash_hex: Some(hex::encode(blake3::hash(raw).as_bytes())),
                }),
                now + ttl_secs,
            ),
        );
    }

    /// All page canonical keys (bench profiling: naive-scan baseline
    /// enumerates every page, FTS does not).
    pub fn all_canonicals(&self) -> Vec<String> {
        let conn = match self.db.lock() {
            Ok(c) => c,
            Err(_) => return vec![],
        };
        let mut stmt = match conn.prepare("SELECT canonical FROM pages") {
            Ok(s) => s,
            Err(_) => return vec![],
        };
        let rows = stmt.query_map([], |r| r.get::<_, String>(0));
        match rows {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(_) => vec![],
        }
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
        // BM25F-style field weights (change 006): columns are
        // (canonical UNINDEXED, title, text) — a title hit is a much
        // stronger signal than a body hit, hence weight 2.0 vs 1.0.
        // Best-chunk-per-page aggregation in SQL (review HIGH-1'):
        // subquery computes bm25 per chunk row, outer query groups by
        // canonical keeping MIN(score) — a 64-chunk page cannot starve
        // others under LIMIT. Row-wise over-fetch below is only a
        // fallback for builds rejecting the grouped form (logged).
        if let Ok(mut stmt) = conn.prepare(
            "SELECT canonical, MIN(s) FROM (SELECT canonical, bm25(pages_fts, 0.0, 2.0, 1.0) AS s FROM pages_fts WHERE pages_fts MATCH ?1) GROUP BY canonical ORDER BY 2 LIMIT ?2",
        ) {
            let rows = stmt.query_map(params![expr, limit as i64], |r| r.get::<_, String>(0));
            if let Ok(rows) = rows {
                let collected: Result<Vec<String>, _> = rows.collect();
                if let Ok(v) = collected {
                    return v;
                }
            }
            tracing::warn!("fts grouped query failed; falling back to row-wise over-fetch");
        }
        let mut stmt = match conn.prepare("SELECT canonical FROM pages_fts WHERE pages_fts MATCH ?1 ORDER BY bm25(pages_fts, 0.0, 2.0, 1.0) LIMIT ?2") { Ok(s) => s, Err(_) => return vec![] };
        // Fallback: over-fetch (64x, capped) then dedup canonicals.
        let fetch_limit = (limit * 64).min(1024).max(limit);
        let rows = stmt.query_map(params![expr, fetch_limit as i64], |r| r.get::<_, String>(0));
        match rows {
            Ok(rows) => {
                let mut seen = std::collections::HashSet::new();
                let mut out = Vec::new();
                for r in rows.filter_map(|r| r.ok()) {
                    if seen.insert(r.clone()) {
                        out.push(r);
                        if out.len() >= limit {
                            break;
                        }
                    }
                }
                out
            }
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
        let live_bytes = {
            let fl: i64 = conn
                .as_ref()
                .and_then(|c| {
                    c.query_row("PRAGMA freelist_count", [], |r| r.get::<_, i64>(0))
                        .ok()
                })
                .unwrap_or(0);
            (page_count - fl).max(0) * page_size
        };
        let wal_bytes = self
            .db_path
            .as_ref()
            .map(|p| {
                std::fs::metadata(format!("{}-wal", p.display()))
                    .map(|m| m.len() as i64)
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        CacheStats {
            pages,
            searches,
            db_bytes: page_count * page_size,
            live_bytes,
            wal_bytes,
            expired_searches: expired,
            search_l1_hits: self.search_l1_hits.load(Ordering::Relaxed),
            search_l2_hits: self.search_l2_hits.load(Ordering::Relaxed),
            page_l1_hits: self.page_l1_hits.load(Ordering::Relaxed),
            page_l2_hits: self.page_l2_hits.load(Ordering::Relaxed),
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
            let _ = conn.execute(
                "DELETE FROM aliases WHERE final IN (SELECT canonical FROM pages WHERE expires_at<=?1)",
                params![now],
            );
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
    fn chunk_text_packing_boundaries_and_cap() {
        // Paragraph packing with CJK boundaries.
        let text = "第一段落です。\n\n第二段落も同様です。\n\nThird paragraph here.";
        let cs = chunk_text(text);
        assert_eq!(cs.len(), 1, "small paragraphs pack into one chunk: {cs:?}");
        assert!(cs[0].contains("第三") || cs[0].contains("Third"));
        // Oversized paragraph hard-splits at char boundaries (no panic
        // mid-char for multi-byte text).
        let big = "あ".repeat(5000);
        let cs = chunk_text(&big);
        assert!(cs.len() >= 2 && cs.len() <= 64, "{}", cs.len());
        assert!(cs.iter().all(|c| c.chars().count() <= 2000));
        assert_eq!(cs.concat().chars().count(), 5000);
        // Cap honored.
        let many = (0..200)
            .map(|_| "word ".repeat(50))
            .collect::<Vec<_>>()
            .join("\n\n");
        let cs = chunk_text(&many);
        assert!(cs.len() <= 64);
        // Empty/whitespace-only -> no chunks.
        assert!(chunk_text("  \n\n ").is_empty());
    }
    #[test]
    fn search_pages_many_chunk_page_does_not_starve_others() {
        // HIGH-1 regression: a 64-chunk title-hit page must not crowd
        // out other pages when limit is small.
        let c = SearchCache::open_in_memory().unwrap();
        let filler = "word ".repeat(400);
        let big_body = (0..80)
            .map(|_| filler.clone())
            .collect::<Vec<_>>()
            .join("\n\n");
        let u1 = "https://example.com/big";
        let u2 = "https://example.com/small";
        c.put_page(
            u1,
            &crate::urlutil::canonicalize(u1),
            "quixoticterm handbook",
            &big_body,
            b"raw1",
            3600,
        );
        c.put_page(
            u2,
            &crate::urlutil::canonicalize(u2),
            "Other",
            "quixoticterm mentioned once here",
            b"raw2",
            3600,
        );
        let hits = c.search_pages("quixoticterm", 2);
        assert_eq!(hits.len(), 2, "both pages must return: {hits:?}");
        assert!(
            hits.contains(&crate::urlutil::canonicalize(u1))
                && hits.contains(&crate::urlutil::canonicalize(u2)),
            "64-chunk page must not starve the second page: {hits:?}"
        );
    }
    #[test]
    fn search_pages_grouped_aggregation_not_starved_by_many_chunk_pages() {
        // HIGH-1' discriminating test: 18 pages x 64 title-matching
        // chunks + 1 small body-hit page, limit=20. Row-wise fallback
        // fetches min(20*64,1024)=1024 rows = exactly 16 big pages, so
        // the small page is starved out under the fallback; only the
        // GROUP BY best-chunk aggregation returns all 19.
        let c = SearchCache::open_in_memory().unwrap();
        let filler = "word ".repeat(400);
        let big_body = (0..80)
            .map(|_| filler.clone())
            .collect::<Vec<_>>()
            .join("\n\n");
        for i in 0..18 {
            let u = format!("https://example.com/big{i}");
            c.put_page(
                &u,
                &crate::urlutil::canonicalize(&u),
                "quixoticterm handbook",
                &big_body,
                b"raw",
                3600,
            );
        }
        let small = "https://example.com/small";
        c.put_page(
            small,
            &crate::urlutil::canonicalize(small),
            "Other",
            "quixoticterm mentioned once here",
            b"raw2",
            3600,
        );
        let hits = c.search_pages("quixoticterm", 20);
        assert_eq!(
            hits.len(),
            19,
            "all pages must return (grouped path): {hits:?}"
        );
        assert!(
            hits.contains(&crate::urlutil::canonicalize(small)),
            "{hits:?}"
        );
    }
    #[test]
    fn search_pages_dedups_chunk_rows() {
        let c = SearchCache::open_in_memory().unwrap();
        let url = "https://example.com/multi";
        let canon = crate::urlutil::canonicalize(url);
        let body = format!(
            "{}\n\n{}quixoticterm middle chunk{}\n\n{}quixoticterm again{}",
            "alpha ".repeat(300),
            "beta ".repeat(300),
            "gamma ".repeat(300),
            "delta ".repeat(10),
            "epsilon ".repeat(300)
        );
        c.put_page(url, &canon, "Multi", &body, b"raw", 3600);
        let hits = c.search_pages("quixoticterm", 5);
        assert_eq!(hits, vec![canon.clone()], "canonical deduped: {hits:?}");
    }
    #[test]
    fn fts_title_match_outranks_body_match() {
        // BM25F (change 006): identical term frequency, term in title
        // vs body only — title hit must rank first.
        let c = SearchCache::open_in_memory().unwrap();
        let body_url = "https://example.com/body-hit";
        let title_url = "https://example.com/title-hit";
        let filler = "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ".repeat(20);
        c.put_page(
            body_url,
            &crate::urlutil::canonicalize(body_url),
            "Unrelated heading",
            &format!("{filler} quixoticterm {filler}"),
            b"raw1",
            3600,
        );
        c.put_page(
            title_url,
            &crate::urlutil::canonicalize(title_url),
            "quixoticterm guide",
            &format!("{filler} other words here {filler}"),
            b"raw2",
            3600,
        );
        let hits = c.search_pages("quixoticterm", 5);
        assert_eq!(hits.len(), 2, "hits: {hits:?}");
        assert_eq!(
            hits[0],
            crate::urlutil::canonicalize(title_url),
            "title match must outrank body match: {hits:?}"
        );
    }
    #[test]
    fn policy_fingerprint_separates_tor_mode() {
        // ADR-0015: Tor-fetched content must never serve on the
        // clearnet path (and vice versa) — fingerprint must differ.
        let plain = crate::config::Config::default();
        let tor = crate::config::Config {
            tor_socks5h: Some("socks5h://127.0.0.1:9050".into()),
            ..Default::default()
        };
        assert_ne!(policy_fingerprint(&plain), policy_fingerprint(&tor));
    }
    #[test]
    fn must_revalidate_persists_across_put_and_update() {
        // Lane A: origin revalidation demand is persisted (DB + L1) so
        // stale-if-error can hard-exclude such rows (ADR-0014).
        let c = SearchCache::open_in_memory().unwrap();
        let url = "https://example.com/nc";
        let canon = crate::urlutil::canonicalize(url);
        let put = |mr: bool, ttl: i64| {
            c.put_page_full(&PagePut {
                url,
                canonical: &canon,
                title: "NC",
                text: "must revalidate body text",
                raw: b"nc-raw",
                ttl_secs: ttl,
                etag: None,
                last_modified: None,
                provider: "web_fetch",
                policy_fp: "fp",
                vary: None,
                must_revalidate: mr,
            });
        };
        put(true, 0);
        let got = c.get_page_any(&canon).unwrap();
        assert!(got.must_revalidate);
        // L1 invalidation forces the DB read path (persisted value).
        c.invalidate_page_l1(&canon);
        assert!(c.get_page_any(&canon).unwrap().must_revalidate);
        // set_must_revalidate flips it (304 path).
        c.set_must_revalidate(&canon, false);
        c.invalidate_page_l1(&canon);
        assert!(!c.get_page_any(&canon).unwrap().must_revalidate);
        // Same-hash update path also updates the flag.
        put(true, 3600);
        c.invalidate_page_l1(&canon);
        assert!(c.get_page_any(&canon).unwrap().must_revalidate);
    }
    #[test]
    fn capacity_eviction_removes_oldest_pages() {
        let c = SearchCache::open_in_memory().unwrap();
        for i in 0..5 {
            let url = format!("https://example.com/p{i}");
            let canon = crate::urlutil::canonicalize(&url);
            c.put_page(&url, &canon, "T", "tokio async text", b"raw-bytes", 3600);
        }
        assert_eq!(c.stats().pages, 5);
        c.enforce_capacity_now(1); // 1 byte cap: everything must go
        assert_eq!(c.stats().pages, 0, "over-capacity pages must be evicted");
        assert!(c
            .get_page(&crate::urlutil::canonicalize("https://example.com/p0"))
            .is_none());
    }

    #[test]
    fn hash_key_no_delimiter_collision() {
        assert_ne!(hash_key(&["ab", "c"]), hash_key(&["a", "bc"]));
    }

    #[test]
    fn content_hash_provenance_exposed_on_cached_page() {
        // P0 provenance: Blake3 hex hash must survive put → get round-trip.
        let c = SearchCache::open_in_memory().unwrap();
        let url = "https://example.com/prov";
        let canon = crate::urlutil::canonicalize(url);
        let raw = b"provenance-test-body";
        let expected = hex::encode(blake3::hash(raw).as_bytes());
        c.put_page(url, &canon, "Prov", "body text", raw, 3600);
        let page = c.get_page(&canon).expect("page must exist");
        assert_eq!(
            page.raw_hash_hex.as_deref(),
            Some(expected.as_str()),
            "raw_hash_hex must be hex-encoded Blake3 of raw bytes"
        );
        // L2 path (invalidate L1 to force DB read) must also carry it.
        c.invalidate_page_l1(&canon);
        let page_l2 = c.get_page(&canon).expect("page must exist via L2");
        assert_eq!(page_l2.raw_hash_hex.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn raw_hash_hex_none_when_raw_hash_empty() {
        // Defensive contract: if raw_hash is empty (e.g., legacy row or
        // corrupted DB), raw_hash_hex must resolve to None rather than
        // panicking or producing a bogus value.
        let c = SearchCache::open_in_memory().unwrap();
        let url = "https://example.com/legacy";
        let canon = crate::urlutil::canonicalize(url);
        let raw = b"legacy-body";
        c.put_page(url, &canon, "Legacy", "body text", raw, 3600);
        // Simulate a row with empty raw_hash by calling row_to_page
        // directly with Vec::new() in the raw_hash position.
        let blob = zstd_compress(b"body text").unwrap();
        let synthetic_row: PageRow = (
            url.to_string(),
            "Legacy".to_string(),
            blob,
            1000,
            4600,
            None,
            None,
            "web_fetch".to_string(),
            String::new(),
            None,
            0,
            Vec::new(), // raw_hash absent
        );
        let page = c
            .row_to_page(&canon, synthetic_row)
            .expect("row_to_page must succeed");
        assert_eq!(
            page.raw_hash_hex, None,
            "raw_hash_hex must be None when raw_hash is empty"
        );
    }
}
