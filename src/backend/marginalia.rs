use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct MarginaliaResponse {
    #[serde(default)]
    results: Vec<MarginaliaHit>,
}
#[derive(Debug, Deserialize)]
struct MarginaliaHit {
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
}

/// Marginalia Search API v2 (independent "small web" index). Registered
/// ONLY with the operator's own API key (`SEARCHSPOOL_MARGINALIA_API_KEY`)
/// — the shared `public` test key is never shipped: it is rate-limited
/// for everyone and free-key result data carries CC-BY-NC-SA terms
/// whose redistribution implications are the key holder's decision
/// (see docs/research.md). The key travels in the `API-Key` header and
/// never appears in names/traces/errors.
pub struct MarginaliaBackend {
    client: reqwest::Client,
    api_key: String,
}

impl MarginaliaBackend {
    pub fn new(client: reqwest::Client, api_key: String) -> Self {
        Self { client, api_key }
    }
}

impl SearchBackend for MarginaliaBackend {
    fn name(&self) -> &str {
        "marginalia"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let resp = self
                .client
                .get("https://api2.marginalia-search.com/search")
                .query(&[
                    ("query", query),
                    ("count", &count.clamp(1, 100).to_string()),
                    ("page", "1"),
                ])
                .header("API-Key", &self.api_key)
                .header(reqwest::header::ACCEPT, "application/json")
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
                let ra = super::retry_after_header(&resp);
                return Err(BackendError::RateLimited {
                    retry_after_secs: ra.and_then(|v| super::parse_retry_after(&v)),
                });
            }
            if !status.is_success() {
                // Marginalia signals shared-quota exhaustion with 503 on
                // the public key; for own keys treat 503 as rate limiting
                // so the adaptive bucket halves instead of breaker trips.
                if status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                    return Err(BackendError::RateLimited {
                        retry_after_secs: None,
                    });
                }
                return Err(super::status_error(status, None));
            }
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: MarginaliaResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("marginalia json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .results
                .into_iter()
                .filter(|h| !h.url.is_empty())
                .map(|h| {
                    let snippet: String = h.description.chars().take(300).collect();
                    SearchResult::new(h.url, h.title, snippet, "marginalia")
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
    fn parses_marginalia_shape() {
        let v: MarginaliaResponse = serde_json::from_str(
            r#"{"query":"rust","license":"test","results":[{"url":"https://www.rust-lang.org/","title":"Rust","description":"Empowering everyone"}]}"#,
        )
        .unwrap();
        assert_eq!(v.results[0].title, "Rust");
    }
}
