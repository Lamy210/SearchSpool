//! Research session evidence bundle (ADR-0017).
//!
//! When `Mode::Research` is used, the engine can persist a structured
//! evidence bundle to a temporary directory. The bundle captures the
//! query, timestamp, ranked results with provenance (content hash,
//! source backend, published date), and the backend trace for audit
//! and reproducibility.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A single evidence item extracted from a search result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceItem {
    /// Canonical URL of the result.
    pub url: String,
    /// Title of the result.
    pub title: String,
    /// Snippet or extracted summary.
    pub snippet: String,
    /// Backend/engine that produced this hit (e.g. "searxng", "brave").
    pub source: String,
    /// Optional publication date (ISO-8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    /// Blake3 content hash (hex) if served from local cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
}

/// Structured evidence bundle for a research session.
///
/// Saved as `<timestamp>-<sanitized-query>.json` in the system temp
/// directory under `searchspool-evidence/`. The bundle is self-contained
/// and can be shared or archived independently.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceBundle {
    /// Schema version for forward compatibility.
    pub version: u32,
    /// Original user query.
    pub query: String,
    /// ISO-8601 UTC timestamp of bundle creation.
    pub created_at: String,
    /// Search mode that produced these results.
    pub mode: String,
    /// Ranked evidence items (highest relevance first).
    pub items: Vec<EvidenceItem>,
    /// Backend trace log (e.g. ["cache", "searxng:google", "brave"]).
    pub backend_trace: Vec<String>,
    /// Estimated token count of the original search output.
    pub tokens_est: usize,
    /// Whether the search was served entirely from cache.
    pub cache_hit: bool,
}

impl EvidenceBundle {
    /// Build a bundle from search output components.
    pub fn from_search(
        query: &str,
        mode: &str,
        results: &[crate::model::SearchResult],
        backend_trace: Vec<String>,
        tokens_est: usize,
        cache_hit: bool,
    ) -> Self {
        let items = results
            .iter()
            .map(|r| EvidenceItem {
                url: r.url.clone(),
                title: r.title.clone(),
                snippet: r.snippet.clone(),
                source: r.source.clone(),
                published: r.published.clone(),
                content_hash: r.content_hash.clone(),
            })
            .collect();
        Self {
            version: 1,
            query: query.to_string(),
            created_at: crate::local_docs::utc_now_rfc3339_millis(),
            mode: mode.to_string(),
            items,
            backend_trace,
            tokens_est,
            cache_hit,
        }
    }

    /// Save the bundle to a JSON file in the evidence directory.
    ///
    /// Returns the path to the written file. The filename includes a
    /// timestamp prefix for natural sorting and a sanitized query slug
    /// for human readability.
    pub fn save(&self) -> Result<PathBuf, String> {
        let dir = std::env::temp_dir().join("searchspool-evidence");
        std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create evidence dir: {e}"))?;

        // Sanitize query for filename: lowercase, alphanumeric + hyphens, max 60 chars.
        let slug: String = self
            .query
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .chars()
            .take(60)
            .collect();

        let ts = self.created_at.replace(':', "-").replace('.', "-");
        let filename = format!("{ts}-{slug}.json");
        let path = dir.join(filename);

        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize evidence bundle: {e}"))?;
        std::fs::write(&path, json).map_err(|e| format!("failed to write evidence bundle: {e}"))?;

        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SearchResult;

    #[test]
    fn bundle_roundtrip_serialization() {
        let results = vec![
            SearchResult::new("https://example.com/a", "Title A", "Snippet A", "brave")
                .with_content_hash("abc123"),
            SearchResult::new("https://example.com/b", "Title B", "Snippet B", "searxng"),
        ];
        let bundle = EvidenceBundle::from_search(
            "tokio async runtime",
            "research",
            &results,
            vec!["cache".into(), "brave".into()],
            1500,
            false,
        );
        assert_eq!(bundle.version, 1);
        assert_eq!(bundle.items.len(), 2);
        assert_eq!(bundle.items[0].content_hash.as_deref(), Some("abc123"));
        assert!(bundle.items[1].content_hash.is_none());
        assert_eq!(bundle.mode, "research");

        // Serialize and deserialize.
        let json = serde_json::to_string(&bundle).unwrap();
        let restored: EvidenceBundle = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.query, bundle.query);
        assert_eq!(restored.items.len(), 2);
        assert_eq!(restored.backend_trace, bundle.backend_trace);
    }

    #[test]
    fn save_creates_file_in_temp_dir() {
        let results = vec![SearchResult::new(
            "https://example.com/test",
            "Test",
            "Body",
            "test",
        )];
        let bundle = EvidenceBundle::from_search(
            "test query for evidence",
            "research",
            &results,
            vec![],
            100,
            true,
        );
        let path = bundle.save().unwrap();
        assert!(path.exists(), "evidence file must exist at {path:?}");
        assert!(path.extension().unwrap() == "json");

        // Verify contents are valid JSON.
        let contents = std::fs::read_to_string(&path).unwrap();
        let parsed: EvidenceBundle = serde_json::from_str(&contents).unwrap();
        assert_eq!(parsed.query, "test query for evidence");

        // Cleanup.
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn filename_slug_sanitizes_special_chars() {
        let bundle = EvidenceBundle::from_search(
            "C++ templates & <generics>!@#",
            "research",
            &[],
            vec![],
            0,
            false,
        );
        let path = bundle.save().unwrap();
        let fname = path.file_name().unwrap().to_str().unwrap();
        // Must not contain special chars that break filesystems.
        assert!(!fname.contains('&'));
        assert!(!fname.contains('<'));
        assert!(!fname.contains('>'));
        assert!(!fname.contains('@'));
        assert!(fname.ends_with(".json"));
        let _ = std::fs::remove_file(&path);
    }
}
