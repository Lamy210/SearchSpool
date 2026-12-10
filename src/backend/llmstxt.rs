use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use std::sync::Arc;

/// llms.txt index backend (deep `docs` only): if a docs site publishes an
/// llms.txt index at its origin root (https://llmstxt.org/), fetch it via
/// the SSRF-guarded Fetcher (robots enforced) and surface its links as
/// results, ranked by query-term overlap. The target origin comes from a
/// URL/host token in the query; without one this backend reports Empty.
pub struct LlmsTxtBackend {
    fetcher: Arc<crate::fetch::Fetcher>,
}

impl LlmsTxtBackend {
    pub fn new(fetcher: Arc<crate::fetch::Fetcher>) -> Self {
        Self { fetcher }
    }
}

/// Map a Fetcher error string to a typed backend error (closed kinds
/// only; fetcher messages never contain credentials).
///
/// Discovery semantics (review H3): most origins simply have no
/// llms.txt/OpenAPI doc (404), disallow it in robots, serve it with an
/// odd content type, or sit on a private address — those are
/// ORIGIN-SCOPED "not applicable" outcomes. They map to
/// `BackendError::Empty` (breaker-neutral), never to breaker failures:
/// three ordinary sites must not trip the global discovery breaker.
/// Only genuinely transient/server classes (timeout, 429, 5xx,
/// transport/DNS) stay failures.
pub(crate) fn fetcher_error(e: String) -> BackendError {
    if crate::fetch::is_transport_fetch_error(&e) {
        if e.starts_with("upstream timeout") {
            BackendError::Timeout
        } else {
            BackendError::Transport("connection failed".into())
        }
    } else if e == "upstream HTTP 429" {
        BackendError::RateLimited {
            retry_after_secs: None,
        }
    } else if e.starts_with("upstream HTTP 5") {
        BackendError::Transport(e.chars().take(40).collect())
    } else {
        BackendError::Empty
    }
}

fn query_terms(query: &str) -> Vec<String> {
    query
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '.' && c != '-' && c != '/')
        .filter(|t| t.len() >= 3)
        .map(|t| t.to_string())
        .collect()
}

fn overlap_score(terms: &[String], haystack: &str) -> usize {
    let h = haystack.to_ascii_lowercase();
    terms.iter().filter(|t| h.contains(t.as_str())).count()
}

/// Parse llms.txt markdown links: `- [Title](url): description` and bare
/// `[Title](url)`. Relative URLs resolve against the fetched final URL.
/// Returns (title, absolute_url, description) triples.
pub fn parse_llms_txt(text: &str, base: &url::Url) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(open) = line.find('[') else { continue };
        let Some(close) = line[open..].find(']') else {
            continue;
        };
        let close = open + close;
        let title = line[open + 1..close].trim().to_string();
        let rest = &line[close + 1..];
        if !rest.starts_with('(') {
            continue;
        }
        let Some(end) = rest.find(')') else { continue };
        let href = rest[1..end].trim();
        if href.is_empty() || href.starts_with('#') {
            continue;
        }
        let desc = rest[end + 1..]
            .trim_start()
            .trim_start_matches(':')
            .trim()
            .to_string();
        let abs = match base.join(href) {
            Ok(u) if u.scheme() == "http" || u.scheme() == "https" => u.to_string(),
            _ => continue,
        };
        out.push((title, abs, desc));
    }
    out
}

impl SearchBackend for LlmsTxtBackend {
    fn name(&self) -> &str {
        "llms-txt"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let Some(origin) = super::extract_origin_from_query(query) else {
                return Err(BackendError::Empty);
            };
            let url = format!("{}/llms.txt", origin.as_str().trim_end_matches('/'));
            let fetched = self.fetcher.fetch_url(&url).await.map_err(fetcher_error)?;
            let base = url::Url::parse(&fetched.final_url).unwrap_or(origin);
            let text = crate::fetch::decode_body(&fetched.body, &fetched.content_type);
            // llms.txt is markdown; an HTML interstitial (challenge page)
            // is not an index — refuse rather than mining links from it.
            if fetched.is_html {
                return Err(BackendError::Empty);
            }
            let terms = query_terms(query);
            let mut hits: Vec<(usize, SearchResult)> = parse_llms_txt(&text, &base)
                .into_iter()
                .map(|(title, u, desc)| {
                    let snippet: String = desc.chars().take(300).collect();
                    let hay = format!("{title} {u} {desc}");
                    let score = overlap_score(&terms, &hay);
                    (score, SearchResult::new(u, title, snippet, "llms-txt"))
                })
                .collect();
            hits.sort_by_key(|b| std::cmp::Reverse(b.0));
            let mut out: Vec<SearchResult> = hits.into_iter().map(|(_, r)| r).collect();
            out.truncate(count.max(1));
            if out.is_empty() {
                return Err(BackendError::Empty);
            }
            Ok(out)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fetcher_error_maps_origin_scoped_outcomes_to_empty() {
        // Origin-scoped "not applicable" (review H3): breaker-neutral.
        for e in [
            "upstream HTTP 404",
            "blocked by site robots.txt (set SEARCHSPOOL_RESPECT_ROBOTS=0 to override)",
            "robots.txt unreachable (origin may be down)",
            "unsupported content type: application/octet-stream",
            "refused: example.com resolves to non-public address 127.0.0.1",
            "response too large (over cap)",
        ] {
            assert!(
                matches!(fetcher_error(e.to_string()), BackendError::Empty),
                "must be Empty: {e}"
            );
        }
        // Genuine transient/server classes stay failures.
        assert!(matches!(
            fetcher_error("upstream timeout (overall fetch deadline)".into()),
            BackendError::Timeout
        ));
        assert!(matches!(
            fetcher_error("upstream HTTP 429".into()),
            BackendError::RateLimited { .. }
        ));
        assert!(matches!(
            fetcher_error("upstream HTTP 503".into()),
            BackendError::Transport(_)
        ));
        assert!(matches!(
            fetcher_error("DNS lookup failed for x: io".into()),
            BackendError::Transport(_)
        ));
    }
    #[test]
    fn parses_llms_links_and_resolves_relative() {
        let base = url::Url::parse("https://docs.example.com/llms.txt").unwrap();
        let txt = "# Example Docs\n\n- [Tokio runtime](https://tokio.rs/docs)\n- [Guide](/guide/start): Start here\n- not a link\n- [Empty]()\n";
        let v = parse_llms_txt(txt, &base);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].1, "https://tokio.rs/docs");
        assert_eq!(v[1].1, "https://docs.example.com/guide/start");
        assert_eq!(v[1].2, "Start here");
    }
    #[test]
    fn origin_extraction_from_query() {
        let o = super::super::extract_origin_from_query("tokio docs.example.com guide").unwrap();
        assert_eq!(o.as_str(), "https://docs.example.com/");
        let o = super::super::extract_origin_from_query("see http://127.0.0.1:8080/x y").unwrap();
        assert_eq!(o.as_str(), "http://127.0.0.1:8080/");
        assert!(super::super::extract_origin_from_query("async runtime tutorial").is_none());
        assert!(super::super::extract_origin_from_query("openapi.json spec").is_none());
        let o = super::super::extract_origin_from_query("docs.example.com:8080 guide").unwrap();
        assert_eq!(o.as_str(), "https://docs.example.com:8080/");
        // Bare host with a path: origin is the root (path dropped).
        let o = super::super::extract_origin_from_query("see docs.example.com/guide/start now")
            .unwrap();
        assert_eq!(o.as_str(), "https://docs.example.com/");
        // URL token userinfo is stripped.
        let o = super::super::extract_origin_from_query("https://user:pass@docs.example.com/x")
            .unwrap();
        assert_eq!(o.as_str(), "https://docs.example.com/");
        assert!(o.username().is_empty() && o.password().is_none());
    }
}
