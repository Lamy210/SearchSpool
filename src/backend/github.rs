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

/// GitHub Issues search response (same shape as repos: `{items: [...]}`).
#[derive(Debug, Deserialize)]
struct GithubIssueResponse {
    #[serde(default)]
    items: Vec<GithubIssue>,
}
#[derive(Debug, Deserialize)]
struct GithubIssue {
    html_url: String,
    #[serde(default)]
    title: String,
    /// Body may be null for PRs or truncated results.
    #[serde(default)]
    body: Option<String>,
    /// ISO-8601 creation timestamp.
    #[serde(default)]
    created_at: Option<String>,
    /// Repository name from the nested `repository_url` field.
    #[serde(default)]
    repository_url: Option<String>,
}

/// GitHub Releases list response (array, not paginated search).
#[derive(Debug, Deserialize)]
struct GithubRelease {
    html_url: String,
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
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

impl GithubBackend {
    /// Shared GitHub API error handling: rate limits, blocked, parse errors.
    async fn handle_response(&self, resp: reqwest::Response) -> Result<Vec<u8>, BackendError> {
        let status = resp.status();
        if status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || status == reqwest::StatusCode::FORBIDDEN
        {
            let ra = super::retry_after_header(&resp);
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
        super::read_capped(resp, 1_000_000).await
    }

    /// Extract repo name from a GitHub API repository_url like
    /// `https://api.github.com/repos/owner/repo`.
    fn repo_name_from_api_url(url: &str) -> String {
        url.rsplit('/')
            .take(2)
            .collect::<Vec<_>>()
            .iter()
            .rev()
            .cloned()
            .collect::<Vec<_>>()
            .join("/")
    }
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
            // Fan out: search repositories + issues + releases in parallel.
            let (repos, issues, releases) = tokio::join!(
                self.search_repos(query, count),
                self.search_issues(query, count),
                self.search_releases(query, count),
            );

            let mut out: Vec<SearchResult> = Vec::new();
            let mut first_err: Option<BackendError> = None;

            match repos {
                Ok(r) => out.extend(r),
                Err(e) if first_err.is_none() => first_err = Some(e),
                Err(_) => {}
            }
            match issues {
                Ok(i) => out.extend(i),
                Err(e) if first_err.is_none() => first_err = Some(e),
                Err(_) => {}
            }
            match releases {
                Ok(r) => out.extend(r),
                Err(e) if first_err.is_none() => first_err = Some(e),
                Err(_) => {}
            }

            if out.is_empty() {
                return Err(first_err.unwrap_or(BackendError::Empty));
            }

            out.truncate(count.max(1));
            Ok(out)
        })
    }
}

impl GithubBackend {
    /// Search GitHub repositories (original behavior).
    async fn search_repos(
        &self,
        query: &str,
        count: usize,
    ) -> Result<Vec<SearchResult>, BackendError> {
        let resp = self
            .client
            .get(format!("{}/search/repositories", self.base_url))
            .query(&[("q", query), ("per_page", &count.to_string())])
            .header(reqwest::header::USER_AGENT, ua())
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| super::map_reqwest_err(&e))?;
        let bytes = self.handle_response(resp).await?;
        let parsed: GithubRepoResponse = serde_json::from_slice(&bytes)
            .map_err(|e| BackendError::Parse(format!("github repos json: {e}")))?;
        let out: Vec<SearchResult> = parsed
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
        if out.is_empty() {
            Err(BackendError::Empty)
        } else {
            Ok(out)
        }
    }

    /// Search GitHub Issues and PRs via the `/search/issues` endpoint.
    async fn search_issues(
        &self,
        query: &str,
        count: usize,
    ) -> Result<Vec<SearchResult>, BackendError> {
        let resp = self
            .client
            .get(format!("{}/search/issues", self.base_url))
            .query(&[("q", query), ("per_page", &count.to_string())])
            .header(reqwest::header::USER_AGENT, ua())
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| super::map_reqwest_err(&e))?;
        let bytes = self.handle_response(resp).await?;
        let parsed: GithubIssueResponse = serde_json::from_slice(&bytes)
            .map_err(|e| BackendError::Parse(format!("github issues json: {e}")))?;
        let out: Vec<SearchResult> = parsed
            .items
            .into_iter()
            .filter(|h| !h.html_url.is_empty())
            .map(|h| {
                let snippet = h
                    .body
                    .as_deref()
                    .unwrap_or("")
                    .chars()
                    .take(300)
                    .collect::<String>();
                let repo = h
                    .repository_url
                    .as_deref()
                    .map(Self::repo_name_from_api_url)
                    .unwrap_or_default();
                let title = if repo.is_empty() {
                    h.title
                } else {
                    format!("{} · {}", repo, h.title)
                };
                let mut r = SearchResult::new(h.html_url, title, snippet, "github-api");
                r.published = h.created_at;
                r
            })
            .collect();
        if out.is_empty() {
            Err(BackendError::Empty)
        } else {
            Ok(out)
        }
    }

    /// Search GitHub Releases by querying `/search/repositories` for the
    /// target repo, then fetching its latest releases. This avoids the
    /// lack of a dedicated releases search endpoint.
    ///
    /// Strategy: extract an `owner/repo` token from the query, fetch
    /// `/repos/{owner}/{repo}/releases`, and return them as results.
    async fn search_releases(
        &self,
        query: &str,
        count: usize,
    ) -> Result<Vec<SearchResult>, BackendError> {
        // Try to find an owner/repo pattern in the query.
        let repo_token = query
            .split_whitespace()
            .find(|w| w.contains('/') && !w.starts_with("http"))
            .or_else(|| {
                // Also try matching against known GitHub URL patterns.
                query
                    .split_whitespace()
                    .find(|w| w.contains("github.com/") && w.matches('/').count() >= 2)
            });

        let Some(token) = repo_token else {
            return Err(BackendError::Empty);
        };

        // Normalize: strip protocol/host prefix if present.
        let owner_repo = token
            .trim_start_matches("https://github.com/")
            .trim_start_matches("http://github.com/")
            .trim_end_matches('/')
            .to_string();

        // Validate format: must be exactly owner/repo.
        if owner_repo.matches('/').count() != 1 {
            return Err(BackendError::Empty);
        }

        let url = format!("{}/repos/{}/releases", self.base_url, owner_repo);
        let resp = self
            .client
            .get(&url)
            .query(&[("per_page", &count.min(30).to_string())])
            .header(reqwest::header::USER_AGENT, ua())
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .send()
            .await
            .map_err(|e| super::map_reqwest_err(&e))?;
        let bytes = self.handle_response(resp).await?;
        let releases: Vec<GithubRelease> = serde_json::from_slice(&bytes)
            .map_err(|e| BackendError::Parse(format!("github releases json: {e}")))?;

        let out: Vec<SearchResult> = releases
            .into_iter()
            .filter(|r| !r.html_url.is_empty())
            .map(|r| {
                let title = r.name.unwrap_or_else(|| r.tag_name.clone());
                let snippet = r
                    .body
                    .as_deref()
                    .unwrap_or("")
                    .chars()
                    .take(300)
                    .collect::<String>();
                let mut result = SearchResult::new(
                    r.html_url,
                    format!("{} {}", owner_repo, title),
                    snippet,
                    "github-api",
                );
                result.published = r.published_at;
                result
            })
            .collect();

        if out.is_empty() {
            Err(BackendError::Empty)
        } else {
            Ok(out)
        }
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

    #[test]
    fn parses_github_issue_shape() {
        let v: GithubIssueResponse = serde_json::from_str(
            r#"{"items":[{"html_url":"https://github.com/tokio-rs/tokio/issues/1","title":"Bug report","body":"Something broke","created_at":"2026-12-25T00:00:00Z","repository_url":"https://api.github.com/repos/tokio-rs/tokio"}]}"#,
        )
        .unwrap();
        assert_eq!(v.items.len(), 1);
        assert_eq!(v.items[0].title, "Bug report");
        assert_eq!(
            GithubBackend::repo_name_from_api_url(v.items[0].repository_url.as_deref().unwrap()),
            "tokio-rs/tokio"
        );
    }

    #[test]
    fn parses_github_release_shape() {
        let v: Vec<GithubRelease> = serde_json::from_str(
            r#"[{"html_url":"https://github.com/tokio-rs/tokio/releases/tag/v1.0","tag_name":"v1.0","name":"Tokio 1.0","body":"Release notes here","published_at":"2026-12-25T00:00:00Z"}]"#,
        )
        .unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].tag_name, "v1.0");
        assert_eq!(v[0].name.as_deref(), Some("Tokio 1.0"));
    }

    #[test]
    fn repo_name_extraction() {
        assert_eq!(
            GithubBackend::repo_name_from_api_url("https://api.github.com/repos/owner/repo"),
            "owner/repo"
        );
        assert_eq!(
            GithubBackend::repo_name_from_api_url(
                "https://ghes.example.com/api/v3/repos/my-org/my-repo"
            ),
            "my-org/my-repo"
        );
    }
}
