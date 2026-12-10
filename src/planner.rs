//! Rule-based search planning (change 006): intent/freshness/exactness
//! signals, Context7-style version detection, EN/JA expansion and
//! decomposition into supplementary subqueries. Pure functions, no I/O,
//! no LLM. The original query is ALWAYS executed unchanged; planned
//! variants are strictly supplementary.

use crate::model::Mode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Freshness cues present (today/latest/news/最新…) — suppresses
    /// stale-if-error serving (stale news is worse than an error).
    pub freshness_recent: bool,
    /// Quoted phrase / error code / code span — never decompose.
    pub exact: bool,
    /// Strong version pin per Context7 rules (adjacent to product,
    /// v-prefixed, or dotted), for ranking boost when the caller did
    /// not pass an explicit doc_version.
    pub strong_version: Option<String>,
    /// Subqueries to execute, original first, capped by mode budget.
    pub subqueries: Vec<String>,
}

fn mode_budget(mode: Mode) -> usize {
    match mode {
        Mode::Fast => 1,
        Mode::Balanced => 2,
        Mode::Deep => 3,
        Mode::Research => 4,
    }
}

const FRESHNESS_CUES: &[&str] = &[
    "today",
    "latest",
    "current news",
    "news",
    "changelog",
    "just released",
    "最新",
    "今日",
    "ニュース",
    "リリースノート",
    "アップデート",
];

fn is_fresh(query: &str) -> bool {
    let q = query.to_lowercase();
    FRESHNESS_CUES.iter().any(|c| q.contains(c))
}

fn is_exact(query: &str) -> bool {
    if query.contains('`') {
        return true;
    }
    if query.matches('"').count() >= 2 {
        return true;
    }
    // Error-code / symbol tokens: E0308, ERR_CONN_RESET, foo::bar.
    query.split_whitespace().any(|raw| {
        let t = raw.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | ',' | ';'));
        if t.contains("::") {
            return true;
        }
        let digits = t.chars().filter(|c| c.is_ascii_digit()).count();
        let upper = t.chars().filter(|c| c.is_ascii_uppercase()).count();
        t.len() >= 4
            && digits >= 1
            && upper * 2 >= t.len().saturating_sub(digits)
            && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn is_product_like(tok: &str) -> bool {
    const STOP: &[&str] = &[
        "version", "ver", "upgrade", "from", "to", "the", "a", "an", "for", "in", "on", "is",
        "how", "what", "docs",
    ];
    let t = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.');
    if t.len() < 3 || STOP.iter().any(|s| t.eq_ignore_ascii_case(s)) {
        return false;
    }
    // Capitalized or dotted (Next.js) product token. Bare lowercase
    // words are NOT product-like ("how many cores 8" must not pin).
    t.chars()
        .next()
        .map(|c| c.is_ascii_uppercase())
        .unwrap_or(false)
        || t.contains('.')
}

/// Context7-style strong version detection: a version adjacent to a
/// product name, v-prefixed, or dotted is a strong pin; a bare trailing
/// integer after a common word is weak (ignored); versions inside a
/// migration construction (`upgrade from X to Y`) are suppressed.
pub fn strong_version(query: &str) -> Option<String> {
    let q = query.to_lowercase();
    if q.contains("upgrade from")
        || q.contains("migrate from")
        || q.contains("migration from")
        || q.contains("アップグレード")
        || q.contains("移行")
    {
        return None;
    }
    let toks: Vec<&str> = query.split_whitespace().collect();
    for (i, raw) in toks.iter().enumerate() {
        let t = raw.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | ':' | '(' | ')'));
        // v-prefixed or dotted numeric token.
        let cand = t
            .strip_prefix(['v', 'V'])
            .filter(|r| {
                r.chars()
                    .next()
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false)
            })
            .unwrap_or(t);
        let dotted = cand.contains('.')
            && cand
                .split('.')
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == 'x'));
        if dotted
            && cand
                .chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
        {
            return Some(cand.to_string());
        }
        if let Some(rest) = t.strip_prefix(['v', 'V']) {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return Some(rest.to_string());
            }
        }
        // Bare major adjacent to a product-like token ("Next.js 16").
        if !t.is_empty()
            && t.chars().all(|c| c.is_ascii_digit())
            && i > 0
            && is_product_like(toks[i - 1])
        {
            return Some(t.to_string());
        }
    }
    None
}

/// Curated supplementary expansions (EN tokens and JA substrings).
/// Original query is always retained; these only ADD variants.
const EXPANSIONS_EN: &[(&str, &str)] = &[
    ("k8s", "kubernetes"),
    ("js", "javascript"),
    ("ts", "typescript"),
    ("auth", "authentication"),
    ("async", "asynchronous"),
    ("oauth2", "oauth 2.0"),
];
const EXPANSIONS_JA: &[(&str, &str)] = &[
    ("認証", "authentication"),
    ("認可", "authorization"),
    ("非同期", "async asynchronous"),
    ("並列", "parallel concurrency"),
    ("検索", "search"),
    ("移行", "migration"),
];

fn expansions(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    let toks: Vec<&str> = query.split_whitespace().collect();
    for (from, to) in EXPANSIONS_EN {
        if toks.iter().any(|t| t.eq_ignore_ascii_case(from)) {
            let v = toks
                .iter()
                .map(|t| {
                    if t.eq_ignore_ascii_case(from) {
                        *to
                    } else {
                        *t
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            if v != query {
                out.push(v);
            }
        }
    }
    for (from, to) in EXPANSIONS_JA {
        if query.contains(from) {
            let v = query.replace(from, to);
            if v != query {
                out.push(v);
            }
        }
    }
    out
}

fn decompose(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    // Semicolon-separated parts.
    if query.contains(';') || query.contains('；') {
        for part in query.split([';', '；']) {
            let p = part.trim();
            if p.chars().count() >= 3 && !p.eq_ignore_ascii_case(query) {
                out.push(p.to_string());
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    let lower = query.to_lowercase();
    for sep in [" versus ", " vs "] {
        if let Some(pos) = lower.find(sep) {
            let (a, b) = (query[..pos].trim(), query[pos + sep.len()..].trim());
            if !a.is_empty() && !b.is_empty() {
                out.push(a.to_string());
                out.push(b.to_string());
                return out;
            }
        }
    }
    // "A and B" only when both sides look entity-bearing and the whole
    // query is short — avoids splitting prose.
    if query.split_whitespace().count() <= 12 {
        if let Some(pos) = lower.find(" and ") {
            let (a, b) = (
                query[..pos].trim().to_string(),
                query[pos + 5..].trim().to_string(),
            );
            let entityish = |s: &str| {
                s.split_whitespace().any(|t| {
                    t.chars().any(|c| c.is_ascii_uppercase())
                        || t.contains('.')
                        || t.chars().any(|c| c.is_ascii_digit())
                })
            };
            if entityish(&a) && entityish(&b) {
                out.push(a);
                out.push(b);
            }
        }
    }
    out
}

/// Build the plan for a query+mode. Fast never decomposes (budget 1)
/// but still computes freshness/exactness/version signals.
pub fn plan(query: &str, mode: Mode) -> Plan {
    let exact = is_exact(query);
    let budget = mode_budget(mode);
    let mut subqueries = vec![query.to_string()];
    if !exact && budget > 1 {
        for s in decompose(query) {
            if subqueries.len() >= budget {
                break;
            }
            if !subqueries.iter().any(|x| x == &s) {
                subqueries.push(s);
            }
        }
        for s in expansions(query) {
            if subqueries.len() >= budget {
                break;
            }
            if !subqueries.iter().any(|x| x == &s) {
                subqueries.push(s);
            }
        }
    }
    Plan {
        freshness_recent: is_fresh(query),
        exact,
        strong_version: strong_version(query),
        subqueries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_rules_context7_style() {
        assert_eq!(strong_version("Next.js 16 docs").as_deref(), Some("16"));
        assert_eq!(
            strong_version("tokio v1.75 migration guide").as_deref(),
            Some("1.75")
        );
        assert_eq!(
            strong_version("rust 1.75 release notes").as_deref(),
            Some("1.75")
        );
        assert_eq!(
            strong_version("upgrade from react 17 to react 18").as_deref(),
            None
        );
        assert_eq!(
            strong_version("migrate from tokio 0.2 to 1.0").as_deref(),
            None
        );
        // Bare trailing integer after a common word: weak, ignored.
        assert_eq!(strong_version("how many cores 8").as_deref(), None);
        assert_eq!(strong_version("async runtime tutorial").as_deref(), None);
    }
    #[test]
    fn freshness_and_exact_signals() {
        assert!(plan("latest tokio release news", Mode::Deep).freshness_recent);
        assert!(plan("最新のリリースノート", Mode::Deep).freshness_recent);
        assert!(!plan("tokio async runtime", Mode::Deep).freshness_recent);
        assert!(plan("\"tokio runtime\" tutorial", Mode::Deep).exact);
        assert!(plan("error E0308 mismatched types", Mode::Deep).exact);
        assert!(plan("std::sync::Mutex usage", Mode::Deep).exact);
        assert!(!plan("tokio async runtime", Mode::Deep).exact);
    }
    #[test]
    fn decomposition_and_budgets() {
        let p = plan("tokio vs axum", Mode::Deep);
        assert_eq!(p.subqueries[0], "tokio vs axum");
        assert!(p.subqueries.iter().any(|s| s == "tokio"));
        assert!(p.subqueries.iter().any(|s| s == "axum"));
        // Fast never decomposes.
        assert_eq!(plan("tokio vs axum", Mode::Fast).subqueries.len(), 1);
        // Balanced caps at 2.
        assert!(plan("a; b; c; d", Mode::Balanced).subqueries.len() <= 2);
        // Exact queries never decompose.
        assert_eq!(plan("\"a vs b\"", Mode::Research).subqueries.len(), 1);
    }
    #[test]
    fn expansions_are_supplementary() {
        let p = plan("k8s deployment guide", Mode::Deep);
        assert_eq!(p.subqueries[0], "k8s deployment guide");
        assert!(p.subqueries.iter().any(|s| s.contains("kubernetes")));
        let p = plan("認証 フロー 実装", Mode::Deep);
        assert!(p.subqueries.iter().any(|s| s.contains("authentication")));
    }
}
