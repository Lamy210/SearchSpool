use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct OpenAlexResponse {
    #[serde(default)]
    results: Vec<Work>,
}
#[derive(Debug, Deserialize)]
struct Work {
    #[serde(default)]
    id: String,
    #[serde(default)]
    doi: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    publication_year: Option<i64>,
    #[serde(default, rename = "type")]
    work_type: Option<String>,
    #[serde(default)]
    cited_by_count: Option<u64>,
}

/// OpenAlex official API (keyless, deep `papers` only):
/// https://api.openalex.org/works?search=... — polite-pool friendly via
/// descriptive User-Agent; engine bucket paces ~5 req/s (limit 10/s).
pub struct OpenAlexBackend {
    client: reqwest::Client,
}

impl OpenAlexBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }
}

fn work_to_result(w: Work) -> Option<SearchResult> {
    let title = w
        .display_name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| w.title.filter(|s| !s.trim().is_empty()))
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let url = match w.doi.as_deref().map(|d| d.trim()) {
        Some(d) if !d.is_empty() => {
            let d = d
                .strip_prefix("https://doi.org/")
                .or_else(|| d.strip_prefix("http://doi.org/"))
                .unwrap_or(d);
            format!("https://doi.org/{d}")
        }
        _ => w.id.clone(),
    };
    if url.is_empty() {
        return None;
    }
    let mut bits: Vec<String> = Vec::new();
    if let Some(y) = w.publication_year {
        bits.push(y.to_string());
    }
    if let Some(t) = w.work_type.as_deref().filter(|s| !s.is_empty()) {
        bits.push(t.to_string());
    }
    if let Some(c) = w.cited_by_count {
        bits.push(format!("cited by {c}"));
    }
    let snippet = bits.join(" · ");
    let mut r = SearchResult::new(url, title, snippet, "openalex-api");
    if let Some(y) = w.publication_year {
        r.published = Some(y.to_string());
    }
    Some(r)
}

impl SearchBackend for OpenAlexBackend {
    fn name(&self) -> &str {
        "openalex-api"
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
                .get("https://api.openalex.org/works")
                .query(&[("search", query), ("per-page", &n.to_string())])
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
            let parsed: OpenAlexResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("openalex json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .results
                .into_iter()
                .filter_map(work_to_result)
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
    fn parses_openalex_shape() {
        let v: OpenAlexResponse = serde_json::from_str(
            r#"{"results":[{"id":"https://openalex.org/W1","doi":"https://doi.org/10.1000/xyz","display_name":"Deep Learning","publication_year":2015,"type":"article","cited_by_count":42},{"id":"https://openalex.org/W2","title":"No DOI work","publication_year":2020}]}"#,
        )
        .unwrap();
        let out: Vec<SearchResult> = v.results.into_iter().filter_map(work_to_result).collect();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].url, "https://doi.org/10.1000/xyz");
        assert_eq!(out[0].title, "Deep Learning");
        assert!(out[0].snippet.contains("2015"));
        assert_eq!(out[1].url, "https://openalex.org/W2");
        assert_eq!(out[1].published.as_deref(), Some("2020"));
    }
}
