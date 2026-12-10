use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct GithubRepoResponse {
    #[serde(default)]
    items: Vec<GithubRepo>,
}
#[derive(Debug, Deserialize)]
struct GithubRepo {
    html_url: String,
    #[serde(default)]
    full_name: String,
    #[serde(default)]
    description: Option<String>,
}

/// GitHub repository search via the official REST API (unauthenticated
/// search rate limits apply; the engine token bucket spaces calls).
/// Used for `github` category deep searches and as the fast-mode
/// priority fallback when web backends fail (ADR-0014).
pub struct GithubBackend {
    client: reqwest::Client,
    base_url: String,
}

impl GithubBackend {
    pub fn new(client: reqwest::Client) -> Self {
        Self::new_with_base(client, "https://api.github.com".to_string())
    }
    /// Base override for GHES mirrors/tests (config `github_api_base`).
    pub fn new_with_base(client: reqwest::Client, base_url: String) -> Self {
        Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }
}

fn ua() -> &'static str {
    concat!(
        "SearchSpool/",
        env!("CARGO_PKG_VERSION"),
        " (+https://github.com/Lamy210/SearchSpool)"
    )
}

impl SearchBackend for GithubBackend {
    fn name(&self) -> &str {
        "github-api"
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
                .get(format!("{}/search/repositories", self.base_url))
                .query(&[("q", query), ("per_page", &count.to_string())])
                .header(reqwest::header::USER_AGENT, ua())
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .send()
                .await
                .map_err(|e| super::map_reqwest_err(&e))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || status == reqwest::StatusCode::FORBIDDEN
            {
                let ra = super::retry_after_header(&resp);
                // GitHub secondary rate limits answer 403/429 with retry-after.
                if ra.is_some() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                    return Err(BackendError::RateLimited {
                        retry_after_secs: ra.and_then(|v| super::parse_retry_after(&v)),
                    });
                }
                return Err(BackendError::Blocked);
            }
            if status == reqwest::StatusCode::NOT_FOUND {
                return Err(BackendError::Empty);
            }
            if !status.is_success() {
                return Err(super::status_error(status, None));
            }
            let bytes = super::read_capped(resp, 1_000_000).await?;
            let parsed: GithubRepoResponse = serde_json::from_slice(&bytes)
                .map_err(|e| BackendError::Parse(format!("github json: {e}")))?;
            let mut out: Vec<SearchResult> = parsed
                .items
                .into_iter()
                .filter(|h| !h.html_url.is_empty())
                .map(|h| {
                    SearchResult::new(
                        h.html_url,
                        if h.full_name.is_empty() {
                            "repository".to_string()
                        } else {
                            h.full_name
                        },
                        h.description.unwrap_or_default(),
                        "github-api",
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
    fn parses_github_shape() {
        let v: GithubRepoResponse = serde_json::from_str(
            r#"{"items":[{"html_url":"https://github.com/tokio-rs/tokio","full_name":"tokio-rs/tokio","description":"A runtime for asynchronous Rust"}]}"#,
        )
        .unwrap();
        assert_eq!(v.items.len(), 1);
        assert_eq!(v.items[0].full_name, "tokio-rs/tokio");
    }
}
