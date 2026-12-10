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

/// Parse sitemap `<loc>` entries into (page_urls, child_sitemap_urls).
/// Tolerates attributes on `<loc …>`, CDATA wrappers, and `&amp;`.
pub fn parse_sitemap(text: &str) -> (Vec<String>, Vec<String>) {
    let mut pages = Vec::new();
    let mut children = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("<loc") {
        let after_tag = &rest[start + 4..];
        let Some(gt) = after_tag.find('>') else { break };
        let after = &after_tag[gt + 1..];
        let Some(end) = after.find("</loc>") else {
            break;
        };
        let raw = after[..end].trim();
        let inner = raw
            .strip_prefix("<![CDATA[")
            .and_then(|s| s.strip_suffix("]]>"))
            .unwrap_or(raw);
        let loc = inner.trim().replace("&amp;", "&");
        if loc.ends_with(".xml") || loc.ends_with(".xml.gz") {
            children.push(loc);
        } else if !loc.is_empty() {
            pages.push(loc);
        }
        rest = &after[end + 6..];
    }
    (pages, children)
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
            let origin_s = origin.as_str().trim_end_matches('/').to_string();
            let terms = query_terms(query);
            let mut last_err: Option<BackendError> = None;
            // Discovery chain (change 009): /llms.txt index, then
            // /llms-full.txt (full-text variant), then /sitemap.xml.
            // Origin-scoped misses are Empty (breaker-neutral); only
            // transient/server classes propagate as failures.
            for cand in ["/llms.txt", "/llms-full.txt"] {
                let url = format!("{origin_s}{cand}");
                let fetched = match self.fetcher.fetch_url(&url).await {
                    Ok(f) => f,
                    Err(e) => {
                        let be = fetcher_error(e);
                        if !matches!(be, BackendError::Empty) {
                            if matches!(be, BackendError::RateLimited { .. }) {
                                return Err(be);
                            }
                            last_err = Some(be);
                        }
                        continue;
                    }
                };
                // llms.txt is markdown; an HTML interstitial (challenge
                // page) is not an index — refuse rather than mining it.
                if fetched.is_html {
                    continue;
                }
                let base = url::Url::parse(&fetched.final_url).unwrap_or_else(|_| origin.clone());
                let text = crate::fetch::decode_body(&fetched.body, &fetched.content_type);
                let mut hits: Vec<(usize, SearchResult)> = parse_llms_txt(&text, &base)
                    .into_iter()
                    .map(|(title, u, desc)| {
                        let snippet: String = desc.chars().take(300).collect();
                        let hay = format!("{title} {u} {desc}");
                        let score = overlap_score(&terms, &hay);
                        (score, SearchResult::new(u, title, snippet, "llms-txt"))
                    })
                    .collect();
                if hits.is_empty() {
                    continue;
                }
                hits.sort_by_key(|b| std::cmp::Reverse(b.0));
                let mut out: Vec<SearchResult> = hits.into_iter().map(|(_, r)| r).collect();
                out.truncate(count.max(1));
                return Ok(out);
            }
            // Sitemap fallback: page URLs scored by query-term overlap.
            // Transient/server failures propagate (review M4) instead of
            // being swallowed into breaker-neutral Empty.
            let sm_url = format!("{origin_s}/sitemap.xml");
            let sm_fetched = match self.fetcher.fetch_url(&sm_url).await {
                Ok(f) => Some(f),
                Err(e) => {
                    let be = fetcher_error(e);
                    if !matches!(be, BackendError::Empty) && last_err.is_none() {
                        last_err = Some(be);
                    }
                    None
                }
            };
            if let Some(fetched) = sm_fetched {
                if !fetched.is_html {
                    let text = crate::fetch::decode_body(&fetched.body, &fetched.content_type);
                    let (mut pages, children) = parse_sitemap(&text);
                    // Sitemap index: follow up to 3 children until pages appear.
                    for child in children.iter().take(3) {
                        if !pages.is_empty() {
                            break;
                        }
                        if let Ok(cu) = origin.join(child) {
                            match self.fetcher.fetch_url(cu.as_str()).await {
                                Ok(cf) => {
                                    let ct = crate::fetch::decode_body(&cf.body, &cf.content_type);
                                    pages = parse_sitemap(&ct).0;
                                }
                                Err(e) => {
                                    let be = fetcher_error(e);
                                    if !matches!(be, BackendError::Empty) && last_err.is_none() {
                                        last_err = Some(be);
                                    }
                                }
                            }
                        }
                    }
                    let mut hits: Vec<(usize, SearchResult)> = pages
                        .into_iter()
                        .filter_map(|u| {
                            let parsed = url::Url::parse(&u).ok()?;
                            if parsed.scheme() != "http" && parsed.scheme() != "https" {
                                return None;
                            }
                            let title = parsed
                                .path_segments()
                                .and_then(|mut s| s.by_ref().last())
                                .filter(|s| !s.is_empty())
                                .unwrap_or("page")
                                .to_string();
                            let score = overlap_score(&terms, &u);
                            Some((
                                score,
                                SearchResult::new(
                                    u.clone(),
                                    title,
                                    format!("sitemap entry at {}", parsed.host_str().unwrap_or("")),
                                    "llms-txt",
                                ),
                            ))
                        })
                        .collect();
                    if !hits.is_empty() {
                        hits.sort_by_key(|b| std::cmp::Reverse(b.0));
                        let mut out: Vec<SearchResult> = hits.into_iter().map(|(_, r)| r).collect();
                        out.truncate(count.max(1));
                        return Ok(out);
                    }
                }
            }
            Err(last_err.unwrap_or(BackendError::Empty))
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
    fn parses_sitemap_pages_and_children() {
        let xml = "<urlset><url><loc>https://ex.com/docs/tokio</loc></url><url><loc>https://ex.com/sitemap2.xml</loc></url><url><loc>https://ex.com/guide</loc></url></urlset>";
        let (pages, children) = parse_sitemap(xml);
        assert_eq!(pages.len(), 2);
        assert_eq!(children, vec!["https://ex.com/sitemap2.xml".to_string()]);
        assert!(pages[0].contains("tokio"));
    }
    #[test]
    fn sitemap_tolerates_attrs_cdata_and_amp() {
        let xml = "<urlset><url><loc type=\"page\"><![CDATA[https://ex.com/a?x=1&amp;y=2]]></loc></url><url><loc>https://ex.com/b</loc></url></urlset>";
        let (pages, _) = parse_sitemap(xml);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0], "https://ex.com/a?x=1&y=2");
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
