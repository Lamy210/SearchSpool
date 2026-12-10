use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct MwmblResponse {
    #[serde(default)]
    results: Vec<MwmblHit>,
}
#[derive(Debug, Deserialize)]
struct MwmblHit {
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    content: String,
}

/// Mwmbl v2 search (independent volunteer index). Anonymous quota is
/// 1,000 req/month/IP at 1 req/s — the engine only registers this
/// backend when the operator opts in (`SEARCHSPOOL_ENABLE_MWMBL=1` or
/// a key is configured); the token bucket caps at 1 req/s regardless.
/// ⚠ Result caching/redistribution terms are not yet verified against
/// the full Mwmbl terms — results persist in the local cache like all
/// backends; operators should check https://developer.mwmbl.org/terms/.
pub struct MwmblBackend {
    client: reqwest::Client,
    api_key: Option<String>,
}

impl MwmblBackend {
    pub fn new(client: reqwest::Client, api_key: Option<String>) -> Self {
        Self { client, api_key }
    }
}

impl SearchBackend for MwmblBackend {
    fn name(&self) -> &str {
        "mwmbl"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let mut req = self
                .client
                .get("https://api.mwmbl.org/api/v2/search/")
                .query(&[("q", query)])
                .header(reqwest::header::ACCEPT, "application/json");
            if let Some(k) = &self.api_key {
                req = req.header("X-API-Key", k);
            }
            let resp = req.send().await.map_err(|e| super::map_reqwest_err(&e))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let ra = super::retry_after_header(&resp);
                return Err(BackendError::RateLimited {
                    retry_after_secs: ra.and_then(|v| super::parse_retry_after(&v)),
                });
            }
            if status == reqwest::StatusCode::UNAUTHORIZED
                || status == reqwest::StatusCode::FORBIDDEN
            {
                return Err(BackendError::Auth);
            }
            if !status.is_success() {
                return Err(super::status_error(status, None));
            }
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: MwmblResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("mwmbl json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .results
                .into_iter()
                .filter(|h| !h.url.is_empty())
                .map(|h| {
                    let snippet: String = h.content.chars().take(300).collect();
                    SearchResult::new(
                        h.url.chars().take(2000).collect::<String>(),
                        h.title.chars().take(500).collect::<String>(),
                        snippet,
                        "mwmbl",
                    )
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
    fn parses_mwmbl_v2_shape() {
        let v: MwmblResponse = serde_json::from_str(
            r#"{"query":"rust","number_of_results":2,"results":[{"url":"https://www.rust-lang.org/","title":"Rust","content":"Empowering everyone","engine":"mwmbl","score":1.0},{"url":"","title":"skip","content":"x"}],"monthly_usage":null,"monthly_limit":null}"#,
        )
        .unwrap();
        assert_eq!(v.results.len(), 2);
        assert_eq!(v.results[0].url, "https://www.rust-lang.org/");
    }
}
