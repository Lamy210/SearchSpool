use super::{retry_after_header, BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::{Deserialize, Serialize};

/// Tavily `/search` request body. The API key travels in the JSON
/// body (per Tavily's documented minimal shape), never in the URL,
/// so `map_reqwest_err`'s no-URL-display rule still protects it.
#[derive(Serialize)] // no Debug: struct carries the API key
struct TavilyRequest<'a> {
    api_key: &'a str,
    query: &'a str,
    max_results: usize,
    search_depth: &'a str,
    include_answer: bool,
}

#[derive(Debug, Deserialize)]
struct TavilyResponse {
    #[serde(default)]
    results: Vec<TavilyHit>,
}

// `score` and other upstream fields are intentionally not modelled:
// serde ignores unknown fields by default.
#[derive(Debug, Deserialize)]
struct TavilyHit {
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    published_date: Option<String>,
}

pub struct TavilyBackend {
    client: reqwest::Client,
    api_key: String,
}

impl TavilyBackend {
    pub fn new(client: reqwest::Client, api_key: String) -> Self {
        Self { client, api_key }
    }
}

impl SearchBackend for TavilyBackend {
    fn name(&self) -> &str {
        "tavily"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let body = TavilyRequest {
                api_key: &self.api_key,
                query,
                max_results: count.max(1),
                search_depth: "basic",
                include_answer: false,
            };
            let resp = self
                .client
                .post("https://api.tavily.com/search")
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&body)
                .send()
                .await
                .map_err(|e| super::map_reqwest_err(&e))?;
            let status = resp.status();
            if status == reqwest::StatusCode::UNAUTHORIZED
                || status == reqwest::StatusCode::FORBIDDEN
            {
                return Err(BackendError::Auth);
            }
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let ra = retry_after_header(&resp);
                return Err(BackendError::RateLimited {
                    retry_after_secs: ra.and_then(|v| v.trim().parse().ok()),
                });
            }
            if !status.is_success() {
                return Err(super::status_error(status, None));
            }
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: TavilyResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("tavily json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .results
                .into_iter()
                .filter(|h| !h.url.is_empty())
                .map(|h| {
                    let mut r = SearchResult::new(h.url, h.title, h.content, "tavily");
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
    fn parses_tavily_shape() {
        let v: TavilyResponse = serde_json::from_str(
            r#"{"results":[{"url":"https://example.com/a","title":"A","content":"snip","score":0.9,"published_date":"2026-01-01"}]}"#,
        )
        .unwrap();
        assert_eq!(v.results.len(), 1);
        assert_eq!(v.results[0].url, "https://example.com/a");
        assert_eq!(v.results[0].title, "A");
        assert_eq!(v.results[0].content, "snip");
        assert_eq!(v.results[0].published_date.as_deref(), Some("2026-01-01"));
    }

    #[test]
    fn parses_tavily_hit_without_optional_fields() {
        let v: TavilyResponse =
            serde_json::from_str(r#"{"results":[{"url":"https://example.com/b"}]}"#).unwrap();
        assert_eq!(v.results.len(), 1);
        assert_eq!(v.results[0].title, "");
        assert_eq!(v.results[0].content, "");
        assert_eq!(v.results[0].published_date, None);
    }

    #[test]
    fn parses_tavily_empty_results() {
        let v: TavilyResponse = serde_json::from_str(r#"{"results":[]}"#).unwrap();
        assert!(v.results.is_empty());
    }

    #[test]
    fn serializes_tavily_request_shape() {
        let body = TavilyRequest {
            api_key: "test-key",
            query: "hello",
            max_results: 5,
            search_depth: "basic",
            include_answer: false,
        };
        let v: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&body).unwrap()).unwrap();
        assert_eq!(v["api_key"], "test-key");
        assert_eq!(v["query"], "hello");
        assert_eq!(v["max_results"], 5);
        assert_eq!(v["search_depth"], "basic");
        assert_eq!(v["include_answer"], false);
    }
}
