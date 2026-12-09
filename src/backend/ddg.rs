use super::{status_error, BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use scraper::{Html, Selector};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// EXPERIMENTAL / UNOFFICIAL DuckDuckGo HTML fallback.
///
/// Terms risk: DuckDuckGo requires authorized use and actively blocks
/// automated clients (HTTP 202 empty / 403 / CAPTCHA). This backend is
/// OFF unless SEARCHSPOOL_ALLOW_UNOFFICIAL_SCRAPE=1. It never solves
/// CAPTCHAs, never impersonates a browser TLS fingerprint, never rotates
/// proxies, and is strictly serialized (single permit + minimum interval).
/// On Blocked/RateLimited it stops — the engine may fall back to other
/// configured backends, but this backend itself never retries aggressively.
pub struct DdgBackend {
    client: reqwest::Client,
    user_agent: String,
    gate: tokio::sync::Semaphore,
    last_start: Mutex<Instant>,
    min_interval: Duration,
}

impl DdgBackend {
    pub fn new(client: reqwest::Client, user_agent: String) -> Self {
        Self {
            client,
            user_agent,
            gate: tokio::sync::Semaphore::new(1),
            last_start: Mutex::new(Instant::now()), // first request waits one interval; subtracting can panic on young uptimes
            min_interval: Duration::from_millis(1200),
        }
    }

    async fn throttle(&self) {
        let wait = {
            let last = *self.last_start.lock().unwrap();
            let earliest = last + self.min_interval;
            let now = Instant::now();
            if earliest > now {
                earliest.duration_since(now)
            } else {
                Duration::ZERO
            }
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
        *self.last_start.lock().unwrap() = Instant::now();
    }
}

impl SearchBackend for DdgBackend {
    fn name(&self) -> &str {
        "ddg-unofficial"
    }
    fn serialized(&self) -> bool {
        true
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let _permit = self
                .gate
                .acquire()
                .await
                .map_err(|_| BackendError::Transport("ddg gate closed".into()))?;
            self.throttle().await;
            // lite endpoint first, html endpoint as fallback within this backend.
            match self
                .fetch_and_parse("https://lite.duckduckgo.com/lite/", query, count)
                .await
            {
                Ok(mut v) if !v.is_empty() => {
                    v.truncate(count.max(1));
                    Ok(v)
                }
                Ok(_) => {
                    let mut v = self
                        .fetch_and_parse("https://html.duckduckgo.com/html/", query, count)
                        .await?;
                    v.truncate(count.max(1));
                    if v.is_empty() {
                        Err(BackendError::Blocked)
                    } else {
                        Ok(v)
                    }
                }
                Err(e @ (BackendError::Blocked | BackendError::RateLimited { .. })) => Err(e),
                Err(_) => {
                    // lite transport/parse failure: try html once.
                    let mut v = self
                        .fetch_and_parse("https://html.duckduckgo.com/html/", query, count)
                        .await?;
                    v.truncate(count.max(1));
                    if v.is_empty() {
                        Err(BackendError::Empty)
                    } else {
                        Ok(v)
                    }
                }
            }
        })
    }
}

impl DdgBackend {
    async fn fetch_and_parse(
        &self,
        endpoint: &str,
        query: &str,
        count: usize,
    ) -> Result<Vec<SearchResult>, BackendError> {
        let resp = self
            .client
            .get(endpoint)
            .query(&[("q", query)])
            .header(reqwest::header::USER_AGENT, &self.user_agent)
            .header(reqwest::header::ACCEPT, "text/html")
            .send()
            .await
            .map_err(|e| super::map_reqwest_err(&e))?;
        let status = resp.status();
        if status.as_u16() == 202 {
            return Err(BackendError::Blocked);
        }
        if status == reqwest::StatusCode::FORBIDDEN {
            return Err(BackendError::Blocked);
        }
        if !status.is_success() {
            let ra = super::retry_after_header(&resp);
            return Err(status_error(status, ra.as_deref()));
        }
        let bytes = super::read_capped(resp, 2_000_000).await?;
        let html = String::from_utf8_lossy(&bytes).into_owned();
        let mut hits = parse_ddg_html(&html, count);
        if hits.is_empty() {
            // Challenge pages masquerade as empty results; only then treat
            // anomaly/captcha markers as Blocked (results *about* anomalies
            // parse normally above and are unaffected).
            let low = html.to_ascii_lowercase();
            if low.contains("anomaly") || low.contains("captcha") || low.contains("please complete")
            {
                return Err(BackendError::Blocked);
            }
            return Err(BackendError::Empty);
        }
        Ok(std::mem::take(&mut hits))
    }
}

/// Parse both lite.duckduckgo.com and html.duckduckgo.com result markup.
pub fn parse_ddg_html(html_text: &str, count: usize) -> Vec<SearchResult> {
    let doc = Html::parse_document(html_text);
    let mut out: Vec<SearchResult> = Vec::new();

    // lite: <a class='result-link'> … </a> followed by <td class='result-snippet'>
    if let Ok(sel_link) = Selector::parse("a.result-link") {
        let snip_sel = Selector::parse(".result-snippet, td.result-snippet");
        let snippets: Vec<String> = snip_sel
            .map(|s| {
                doc.select(&s)
                    .map(|n| n.text().collect::<String>().trim().to_string())
                    .collect()
            })
            .unwrap_or_default();
        for (i, a) in doc.select(&sel_link).enumerate() {
            let Some(href) = a.value().attr("href") else {
                continue;
            };
            let url = unwrap_ddg_href(href);
            if url.is_empty() {
                continue;
            }
            let title = a.text().collect::<String>().trim().to_string();
            let snippet = snippets.get(i).cloned().unwrap_or_default();
            out.push(SearchResult::new(url, title, snippet, "ddg-lite"));
            if out.len() >= count.max(1) {
                return out;
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    // html: <a class="result__a"> … </a> with <a class="result__snippet">
    if let Ok(sel_a) = Selector::parse("a.result__a") {
        let snip_sel = Selector::parse("a.result__snippet, .result__snippet");
        let snippets: Vec<String> = snip_sel
            .map(|s| {
                doc.select(&s)
                    .map(|n| n.text().collect::<String>().trim().to_string())
                    .collect()
            })
            .unwrap_or_default();
        for (i, a) in doc.select(&sel_a).enumerate() {
            let Some(href) = a.value().attr("href") else {
                continue;
            };
            let url = unwrap_ddg_href(href);
            if url.is_empty() {
                continue;
            }
            let title = a.text().collect::<String>().trim().to_string();
            let snippet = snippets.get(i).cloned().unwrap_or_default();
            out.push(SearchResult::new(url, title, snippet, "ddg-html"));
            if out.len() >= count.max(1) {
                return out;
            }
        }
    }
    out
}

/// DDG wraps result URLs: //duckduckgo.com/l/?uddg=<percent-encoded>&...
pub fn unwrap_ddg_href(href: &str) -> String {
    let h = href.trim();
    if h.contains("uddg=") {
        if let Ok(u) = url::Url::parse(&format!("https:{h}")).or_else(|_| url::Url::parse(h)) {
            for (k, v) in u.query_pairs() {
                if k == "uddg" {
                    return v.into_owned();
                }
            }
        }
    }
    if let Some(stripped) = h.strip_prefix("//") {
        return format!("https://{stripped}");
    }
    h.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unwrap_redirect() {
        assert_eq!(
            unwrap_ddg_href(
                "//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa%3Fx%3D1&rut=zz"
            ),
            "https://example.com/a?x=1"
        );
    }
    #[test]
    fn parse_lite_markup() {
        let html = r#"<table><tr><td><a class='result-link' href='//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Frust'>Rust lang</a></td></tr><tr><td class='result-snippet'>A language empowering everyone</td></tr></table>"#;
        let hits = parse_ddg_html(html, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "https://example.com/rust");
        assert!(hits[0].snippet.contains("empowering"));
    }
    #[test]
    fn parse_html_markup() {
        let html = r#"<div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Ftokio">Tokio</a><a class="result__snippet">async runtime</a></div>"#;
        let hits = parse_ddg_html(html, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Tokio");
    }
}
