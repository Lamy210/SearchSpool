use super::{retry_after_header, status_error, BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct SearxngResponse {
    #[serde(default)]
    results: Vec<SearxngHit>,
}
#[derive(Debug, Deserialize)]
struct SearxngHit {
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
    #[serde(default, rename = "publishedDate", alias = "published_date")]
    published_date: Option<String>,
}

pub struct SearXngBackend {
    client: reqwest::Client,
    base_url: String,
    name: String,
}

impl SearXngBackend {
    pub fn new(client: reqwest::Client, base_url: String) -> Self {
        // Backend NAME is shown in cache_stats/logs: never embed URL
        // userinfo credentials in it. The request URL itself keeps the
        // operator-configured value (host-side config only).
        let display = match url::Url::parse(&base_url) {
            Ok(mut u) => {
                let _ = u.set_username("");
                let _ = u.set_password(None);
                u.to_string().trim_end_matches('/').to_string()
            }
            Err(_) => "searxng".to_string(),
        };
        Self {
            name: format!("searxng:{display}"),
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }
}

impl SearchBackend for SearXngBackend {
    fn name(&self) -> &str {
        &self.name
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let mut req = self
                .client
                .get(format!("{}/search", self.base_url))
                .query(&[("q", query), ("format", "json"), ("pageno", "1")])
                .header(reqwest::header::ACCEPT, "application/json");
            if !lang.is_empty() {
                req = req.query(&[("language", lang)]);
            }
            let resp = req.send().await.map_err(|e| super::map_reqwest_err(&e))?;
            let status = resp.status();
            if status == reqwest::StatusCode::FORBIDDEN {
                // SearXNG returns 403 when format=json is not enabled.
                return Err(BackendError::DisabledFormat);
            }
            if status == reqwest::StatusCode::UNAUTHORIZED {
                return Err(BackendError::Auth);
            }
            if !status.is_success() {
                let ra = retry_after_header(&resp);
                return Err(status_error(status, ra.as_deref()));
            }
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: SearxngResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("searxng json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .results
                .into_iter()
                .filter(|h| !h.url.is_empty())
                .map(|h| {
                    let mut r = SearchResult::new(h.url, h.title, h.content, "searxng");
                    r.published = h.published_date;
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
    fn parses_searxng_shape() {
        let v: SearxngResponse = serde_json::from_str(r#"{"results":[{"url":"https://example.com/a","title":"A","content":"snip","publishedDate":"2026-01-01"}]}"#).unwrap();
        assert_eq!(v.results.len(), 1);
        assert_eq!(v.results[0].published_date.as_deref(), Some("2026-01-01"));
    }
}
