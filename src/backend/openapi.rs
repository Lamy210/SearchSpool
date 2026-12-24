use super::llmstxt::fetcher_error;
use super::{BackendError, BoxFut, SearchBackend};
use crate::model::SearchResult;
use std::sync::Arc;

/// OpenAPI/Swagger discovery backend (deep `docs` only): fetch a well-known
/// spec location at the query's origin through the SSRF-guarded Fetcher
/// and surface its operations (paths) as results. JSON specs are parsed
/// structurally; YAML specs get a best-effort line scan for path keys
/// (no YAML dependency — see docs/research notes). YAML content types are
/// accepted text (see fetcher `ok_text`).
pub struct OpenApiBackend {
    fetcher: Arc<crate::fetch::Fetcher>,
}

const CANDIDATES: &[&str] = &[
    "/openapi.json",
    "/swagger.json",
    "/api/openapi.json",
    "/openapi.yaml",
    "/swagger.yaml",
];

impl OpenApiBackend {
    pub fn new(fetcher: Arc<crate::fetch::Fetcher>) -> Self {
        Self { fetcher }
    }
}

fn query_terms(query: &str) -> Vec<String> {
    query
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '.' && c != '-' && c != '/' && c != '_')
        .filter(|t| t.len() >= 3)
        .map(|t| t.to_string())
        .collect()
}

/// (method, path, summary) triples from a parsed JSON spec.
pub fn ops_from_json(v: &serde_json::Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let info_title = v
        .pointer("/info/title")
        .and_then(|t| t.as_str())
        .unwrap_or("");
    let Some(paths) = v.get("paths").and_then(|p| p.as_object()) else {
        return out;
    };
    let mut keys: Vec<&String> = paths.keys().collect();
    keys.sort();
    for path in keys {
        let Some(ops) = paths.get(path).and_then(|o| o.as_object()) else {
            continue;
        };
        let mut methods: Vec<&String> = ops.keys().collect();
        methods.sort();
        for m in methods {
            let m_low = m.to_ascii_lowercase();
            if !matches!(
                m_low.as_str(),
                "get" | "post" | "put" | "patch" | "delete" | "head" | "options"
            ) {
                continue;
            }
            let op = &ops[m];
            let summary = op
                .get("summary")
                .and_then(|s| s.as_str())
                .or_else(|| op.get("operationId").and_then(|s| s.as_str()))
                .unwrap_or("");
            let mut snippet = String::new();
            if !info_title.is_empty() {
                snippet.push_str(info_title);
            }
            if !summary.is_empty() {
                if !snippet.is_empty() {
                    snippet.push_str(" — ");
                }
                snippet.push_str(summary);
            }
            out.push((m_low.to_ascii_uppercase(), path.clone(), snippet));
        }
    }
    out
}

/// Best-effort YAML scan: path keys are the two-space-indented `/...:` lines
/// under the top-level `paths:` block. `info.title` is picked up likewise.
pub fn ops_from_yaml(text: &str) -> Vec<(String, String, String)> {
    let mut title = String::new();
    let mut in_info = false;
    let mut in_paths = false;
    let mut out: Vec<(String, String, String)> = Vec::new();
    for line in text.lines() {
        if line.starts_with("info:") {
            in_info = true;
            in_paths = false;
            continue;
        }
        if line.starts_with("paths:") {
            in_paths = true;
            in_info = false;
            continue;
        }
        if !line.starts_with(' ') && !line.trim().is_empty() {
            in_info = false;
            in_paths = false;
        }
        if in_info {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("title:") {
                title = rest.trim().trim_matches('"').trim_matches('\'').to_string();
            }
        }
        if in_paths {
            // Path keys: exactly two leading spaces then /path:
            if let Some(rest) = line.strip_prefix("  /") {
                let path = format!("/{}", rest.trim_end_matches(':').trim());
                if !path.contains(' ') && path.len() > 1 {
                    out.push(("GET".to_string(), path, title.clone()));
                }
            }
        }
    }
    out
}

fn spec_ops(body: &[u8], content_type: &str) -> Vec<(String, String, String)> {
    let text = crate::fetch::decode_body(body, content_type);
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            let ops = ops_from_json(&v);
            if !ops.is_empty() {
                return ops;
            }
        }
    }
    ops_from_yaml(&text)
}

impl SearchBackend for OpenApiBackend {
    fn name(&self) -> &str {
        "openapi"
    }
    fn search<'a>(
        &'a self,
        query: &'a str,
        count: usize,
        _lang: &'a str,
    ) -> BoxFut<'a, Result<Vec<SearchResult>, BackendError>> {
        Box::pin(async move {
            let Some(origin) = super::extract_origin_from_query(query) else {
                return Err(BackendError::Empty);
            };
            let origin_s = origin.as_str().trim_end_matches('/');
            let terms = query_terms(query);
            let mut last_err: Option<BackendError> = None;
            for cand in CANDIDATES {
                let url = format!("{origin_s}{cand}");
                let fetched = match self.fetcher.fetch_url(&url).await {
                    Ok(f) => f,
                    Err(e) => {
                        let be = fetcher_error(e);
                        // Politeness: a 429 means stop probing this origin
                        // (one engine bucket token must not fan out to
                        // five more fetches — review nit).
                        if matches!(be, BackendError::RateLimited { .. }) {
                            return Err(be);
                        }
                        last_err = Some(be);
                        continue;
                    }
                };
                if fetched.is_html {
                    continue;
                }
                let ops = spec_ops(&fetched.body, &fetched.content_type);
                if ops.is_empty() {
                    continue;
                }
                let mut hits: Vec<(usize, SearchResult)> = ops
                    .into_iter()
                    .map(|(method, path, snippet)| {
                        let hay = format!("{method} {path} {snippet}");
                        let score = terms
                            .iter()
                            .filter(|t| hay.to_ascii_lowercase().contains(t.as_str()))
                            .count();
                        let snip: String = snippet.chars().take(300).collect();
                        // Parsed join (not string concat): spec-controlled
                        // paths are percent-encoded by the URL parser, so
                        // a hostile path cannot inject newlines/structure
                        // into rendered output (review nit).
                        let url = origin.join(&path).map(|u| u.to_string());
                        (
                            score,
                            SearchResult {
                                url: url.unwrap_or_default(),
                                title: format!("{method} {path}"),
                                snippet: snip,
                                source: "openapi".to_string(),
                                published: None,
                                content_hash: None,
                            },
                        )
                    })
                    .collect();
                hits.sort_by_key(|b| std::cmp::Reverse(b.0));
                let mut out: Vec<SearchResult> = hits
                    .into_iter()
                    .map(|(_, r)| r)
                    .filter(|r| !r.url.is_empty())
                    .collect();
                out.truncate(count.max(1));
                if out.is_empty() {
                    return Err(BackendError::Empty);
                }
                return Ok(out);
            }
            Err(last_err.unwrap_or(BackendError::Empty))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_json_spec_paths() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"info":{"title":"Pets API"},"paths":{"/pets":{"get":{"summary":"List pets"},"post":{"operationId":"createPet"}},"/pets/{id}":{"delete":{}}}}"#,
        )
        .unwrap();
        let ops = ops_from_json(&v);
        assert_eq!(ops.len(), 3);
        assert!(ops
            .iter()
            .any(|(m, p, s)| m == "GET" && p == "/pets" && s.contains("List pets")));
        assert!(ops.iter().any(|(m, p, _)| m == "POST" && p == "/pets"));
    }
    #[test]
    fn scans_yaml_spec_paths() {
        let y = "info:\n  title: Pets API\npaths:\n  /pets:\n    get:\n      summary: List\n  /stores/{id}:\n    get:\n      summary: One\n";
        let ops = ops_from_yaml(y);
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].1, "/pets");
        assert_eq!(ops[1].1, "/stores/{id}");
        assert!(ops[0].2.contains("Pets API"));
    }
}
