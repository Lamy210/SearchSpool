use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;

/// arXiv official API (keyless, deep `papers` only):
/// https://export.arxiv.org/api/query — Atom XML. arXiv asks for polite
/// pacing (>=3s between requests); the engine bucket for `arxiv-api`
/// enforces ~1 req/3s (no evasion). Parsed by split-scan (no XML dep).
pub struct ArxivBackend {
    client: reqwest::Client,
}

impl ArxivBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn tag_text<'a>(chunk: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = chunk.find(&open)? + open.len();
    let end = chunk[start..].find(&close)? + start;
    Some(chunk[start..end].trim())
}

/// (id-url, title, summary, published) per Atom <entry>.
pub fn parse_arxiv_atom(xml: &str) -> Vec<(String, String, String, String)> {
    let mut out = Vec::new();
    for chunk in xml.split("<entry>").skip(1) {
        let Some(id) = tag_text(chunk, "id") else {
            continue;
        };
        let title = tag_text(chunk, "title").unwrap_or("");
        let summary = tag_text(chunk, "summary").unwrap_or("");
        let published = tag_text(chunk, "published").unwrap_or("");
        out.push((
            xml_unescape(id),
            collapse_ws(&xml_unescape(title)),
            collapse_ws(&xml_unescape(summary)),
            published.to_string(),
        ));
    }
    out
}

impl SearchBackend for ArxivBackend {
    fn name(&self) -> &str {
        "arxiv-api"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let n = count.clamp(1, 50);
            let resp = self
                .client
                .get("https://export.arxiv.org/api/query")
                .query(&[
                    ("search_query", &format!("all:{query}")),
                    ("start", &"0".to_string()),
                    ("max_results", &n.to_string()),
                ])
                .header(
                    reqwest::header::USER_AGENT,
                    concat!(
                        "SearchSpool/",
                        env!("CARGO_PKG_VERSION"),
                        " (+https://github.com/Lamy210/SearchSpool)"
                    ),
                )
                .send()
                .await
                .map_err(|e| super::map_reqwest_err(&e))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let ra = super::retry_after_header(&resp);
                return Err(BackendError::RateLimited {
                    retry_after_secs: ra.and_then(|v| super::parse_retry_after(&v)),
                });
            }
            if !status.is_success() {
                return Err(super::status_error(status, None));
            }
            let bytes = super::read_capped(resp, 2_000_000).await?;
            let xml = String::from_utf8_lossy(&bytes);
            let mut out: Vec<SearchResult> = parse_arxiv_atom(&xml)
                .into_iter()
                .filter(|(id, title, _, _)| !id.is_empty() && !title.is_empty())
                .map(|(id, title, summary, published)| {
                    let snip: String = summary.chars().take(300).collect();
                    let mut r = SearchResult::new(id, title, snip, "arxiv-api");
                    if !published.is_empty() {
                        r.published = Some(published);
                    }
                    r
                })
                .collect();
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
    fn parses_atom_entries() {
        let xml = "<feed><entry><id>http://arxiv.org/abs/2401.00001v2</id><title>Attention Is
All You Need &amp; More</title><published>2024-01-01T00:00:00Z</published><summary>We propose
a transformer.</summary></entry><entry><id>http://arxiv.org/abs/2401.00002</id><title>Second</title><published>2024-02-01T00:00:00Z</published><summary>s2</summary></entry></feed>";
        let v = parse_arxiv_atom(xml);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, "http://arxiv.org/abs/2401.00001v2");
        assert!(v[0].1.contains("& More"), "{}", v[0].1);
        assert_eq!(v[0].2, "We propose a transformer.");
        assert_eq!(v[1].3, "2024-02-01T00:00:00Z");
    }
}
