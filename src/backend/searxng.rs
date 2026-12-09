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

/// Some engines (brave) emit instance-relative redirector links
/// (`http:///go/v1/...` with an empty host, or `/go/...`). Resolve them
/// against the configured instance base so agents get a usable URL
/// (the instance 302s to the real target, which web_fetch follows).
fn absolutize(base: &str, url: &str) -> String {
    let base_url = format!("{}/", base.trim_end_matches('/'));
    let Ok(b) = url::Url::parse(&base_url) else {
        return url.to_string();
    };
    // Empty-host redirector links ("http:///go/v1/...") parse with host
    // "go" in the url crate — detect the triple-slash form textually.
    if url.starts_with("http:///") || url.starts_with("https:///") {
        if let Some(pos) = url.find("/go/") {
            return b
                .join(&url[pos..])
                .map(|j| j.to_string())
                .unwrap_or_else(|_| url.to_string());
        }
    }
    if let Ok(u) = url::Url::parse(url) {
        if u.host_str().map(|h| !h.is_empty()).unwrap_or(false) {
            return url.to_string();
        }
        return b
            .join(u.path())
            .map(|j| j.to_string())
            .unwrap_or_else(|_| url.to_string());
    }
    // Parse failure: typically an empty-host absolute URL like
    // "http:///go/v1/..." from brave-engine redirector links.
    if let Some(pos) = url.find(":///") {
        let path = &url[pos + 3..];
        return b
            .join(path)
            .map(|j| j.to_string())
            .unwrap_or_else(|_| url.to_string());
    }
    if url.starts_with('/') {
        return b
            .join(url)
            .map(|j| j.to_string())
            .unwrap_or_else(|_| url.to_string());
    }
    url.to_string()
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
                    let url = absolutize(&self.base_url, &h.url);
                    let mut r = SearchResult::new(url, h.title, h.content, "searxng");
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
    fn absolutizes_relative_go_links() {
        assert_eq!(
            absolutize("http://127.0.0.1:18888", "http:///go/v1/abc"),
            "http://127.0.0.1:18888/go/v1/abc"
        );
        assert_eq!(
            absolutize("http://127.0.0.1:18888/", "/go/v1/xyz"),
            "http://127.0.0.1:18888/go/v1/xyz"
        );
        assert_eq!(
            absolutize("http://127.0.0.1:18888", "https://tokio.rs/docs"),
            "https://tokio.rs/docs"
        );
    }

    #[test]
    fn parses_searxng_shape() {
        let v: SearxngResponse = serde_json::from_str(r#"{"results":[{"url":"https://example.com/a","title":"A","content":"snip","publishedDate":"2026-01-01"}]}"#).unwrap();
        assert_eq!(v.results.len(), 1);
        assert_eq!(v.results[0].published_date.as_deref(), Some("2026-01-01"));
    }
}
