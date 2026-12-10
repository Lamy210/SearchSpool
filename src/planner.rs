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
        let letters = t.chars().filter(|c| c.is_ascii_alphabetic()).count();
        let upper = t.chars().filter(|c| c.is_ascii_uppercase()).count();
        // Require at least one letter and one uppercase: pure-digit
        // tokens ("2026", "12345") must NOT mark the query exact.
        t.len() >= 4
            && digits >= 1
            && letters >= 1
            && upper >= 1
            && upper * 2 >= letters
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
/// product name, v-prefixed (dotted, or single-int with product/context),
/// or dotted is a strong pin; bare integers after common/sentence-start
/// words are weak (ignored); versions inside migration constructions
/// (`upgrade/migrate ...Older... to ...Newer...`, JA `移行` with `から`)
/// are suppressed. IPv4-shaped tokens never pin.
pub fn strong_version(query: &str) -> Option<String> {
    let q = query.to_lowercase();
    let migration = (q.contains("upgrade") || q.contains("migrate") || q.contains("moving"))
        && (q.contains(" from ") || q.contains(" to "));
    let ja_migration = q.contains("移行") && q.contains("から");
    if migration || ja_migration {
        return None;
    }
    let toks: Vec<&str> = query.split_whitespace().collect();
    let is_dotted = |cand: &str| -> bool {
        let parts: Vec<&str> = cand.split('.').collect();
        (2..=3).contains(&parts.len())
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == 'x'))
            && parts[0]
                .chars()
                .next()
                .map(|c| c.is_ascii_digit())
                .unwrap_or(false)
    };
    for (i, raw) in toks.iter().enumerate() {
        let t = raw.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | ':' | '(' | ')'));
        let prev = if i > 0 { Some(toks[i - 1]) } else { None };
        let prev_product = prev.map(is_product_like).unwrap_or(false);
        let prev_dotted = prev.map(|p| p.contains('.')).unwrap_or(false);
        let next_ctx = toks
            .get(i + 1)
            .map(|n| {
                let n = n.to_ascii_lowercase();
                matches!(
                    n.trim_matches(|c: char| !c.is_ascii_alphanumeric()),
                    "docs" | "version" | "release" | "guide" | "api" | "migration" | "changelog"
                )
            })
            .unwrap_or(false);
        // Dotted with optional v prefix.
        let cand = t
            .strip_prefix(['v', 'V'])
            .filter(|r| {
                r.chars()
                    .next()
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false)
            })
            .unwrap_or(t);
        if is_dotted(cand) {
            return Some(cand.to_string());
        }
        // v-prefixed single integer: needs product context either side
        // ("v8 engine" alone does NOT pin — v8 is itself the product).
        if let Some(rest) = t.strip_prefix(['v', 'V']) {
            if !rest.is_empty()
                && rest.chars().all(|c| c.is_ascii_digit())
                && (prev_product || next_ctx)
            {
                return Some(rest.to_string());
            }
        }
        // Bare major: dotted product immediately before, or capitalized
        // product not in sentence-start position ("Next.js 16",
        // "React 18" mid-query; "Many cores 8" / "Chapter 3" rejected).
        if !t.is_empty()
            && t.chars().all(|c| c.is_ascii_digit())
            && i > 0
            && (prev_dotted || (i >= 2 && prev_product))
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

/// ASCII-case-insensitive find on the ORIGINAL string (byte offsets are
/// char boundaries: matched bytes are ASCII-equal to the needle).
/// Lowercasing the whole query first would misalign offsets for chars
/// whose lowercase changes byte length (Kelvin sign U+212A…) — panic.
fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || hb.len() < nb.len() {
        return None;
    }
    (0..=hb.len() - nb.len())
        .find(|&i| haystack.is_char_boundary(i) && hb[i..i + nb.len()].eq_ignore_ascii_case(nb))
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
    for sep in [" versus ", " vs "] {
        if let Some(pos) = find_ci(query, sep) {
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
        if let Some(pos) = find_ci(query, " and ") {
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

/// RM3-lite pseudo-relevance feedback expansion (change 014):
/// frequent non-stopword terms (excluding query terms) from the top
/// preliminary hits, as a supplementary query string. None when fewer
/// than 2 candidate terms — blind PRF on weak first passes drifts.
pub fn prf_expansion(top: &[crate::model::SearchResult], query: &str) -> Option<String> {
    const STOP: &[&str] = &[
        "the", "and", "for", "with", "this", "that", "from", "your", "you", "are", "http", "https",
        "www", "com", "org", "docs", "doc",
    ];
    let qterms: std::collections::HashSet<String> = query
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|s| s.to_string())
        .collect();
    let mut freq: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for r in top {
        let hay = format!("{} {}", r.title, r.snippet).to_ascii_lowercase();
        for tok in hay.split(|c: char| !c.is_alphanumeric()) {
            if tok.chars().count() < 4
                || tok.parse::<f64>().is_ok()
                || STOP.contains(&tok)
                || qterms.contains(tok)
            {
                continue;
            }
            *freq.entry(tok.to_string()).or_insert(0) += 1;
        }
    }
    let mut terms: Vec<(usize, String)> = freq.into_iter().map(|(w, c)| (c, w)).collect();
    terms.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let picked: Vec<String> = terms.into_iter().take(5).map(|(_, w)| w).collect();
    if picked.len() < 2 {
        return None;
    }
    Some(picked.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prf_expansion_terms() {
        use crate::model::SearchResult;
        let hits = vec![
            SearchResult::new(
                "https://a.example/1",
                "Tokio runtime guide",
                "async tasks scheduling executor runtime futures",
                "searxng",
            ),
            SearchResult::new(
                "https://b.example/2",
                "Async runtime deep dive",
                "scheduler tasks futures reactor runtime",
                "searxng",
            ),
        ];
        let exp = prf_expansion(&hits, "tokio async").expect("expansion terms");
        let terms: Vec<&str> = exp.split(' ').collect();
        assert!(terms.len() >= 2 && terms.len() <= 5, "{exp}");
        assert!(
            terms.iter().all(|t| *t != "tokio" && *t != "async"),
            "query terms excluded: {exp}"
        );
        assert!(terms.iter().any(|t| [
            "runtime",
            "tasks",
            "futures",
            "scheduler",
            "executor",
            "reactor"
        ]
        .contains(t)));
        // Too few candidate terms -> None (no blind drift).
        let thin = vec![SearchResult::new("https://a.example/", "x", "y z", "s")];
        assert_eq!(prf_expansion(&thin, "tokio async"), None);
    }
    #[test]
    fn prf_expansion_excludes_stopwords() {
        use crate::model::SearchResult;
        // Stopwords (>= 4 chars, so the length floor alone does not
        // filter them) dominate raw frequency; they must still never
        // be picked, while real terms survive.
        let hits = vec![
            SearchResult::new(
                "https://a.example/1",
                "with this that from your guide",
                "with this that from your runtime tasks scheduling",
                "searxng",
            ),
            SearchResult::new(
                "https://b.example/2",
                "with from your docs",
                "runtime tasks executor futures reactor",
                "searxng",
            ),
        ];
        let exp = prf_expansion(&hits, "tokio").expect("expansion terms");
        let terms: Vec<&str> = exp.split(' ').collect();
        assert!(terms.len() >= 2, "{exp}");
        for stop in ["with", "this", "that", "from", "your", "docs"] {
            assert!(
                !terms.contains(&stop),
                "stopword {stop} leaked into expansion: {exp}"
            );
        }
        assert!(
            terms.iter().any(|t| ["runtime", "tasks"].contains(t)),
            "{exp}"
        );
    }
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
        assert_eq!(strong_version("migrate React 17 to 18").as_deref(), None);
        assert_eq!(strong_version("Upgrade React 17 to 18").as_deref(), None);
        // IPv4 shapes and product-name v8 must not pin.
        assert_eq!(
            strong_version("connect to 192.168.1.1 setup").as_deref(),
            None
        );
        assert_eq!(strong_version("v8 engine javascript").as_deref(), None);
        assert_eq!(strong_version("Chapter 3 summary").as_deref(), None);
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
        // Pure-digit tokens are NOT exact (expansions must still fire).
        assert!(!plan("k8s deployment 2026", Mode::Deep).exact);
        assert!(plan("k8s deployment 2026", Mode::Deep)
            .subqueries
            .iter()
            .any(|s| s.contains("kubernetes")));
        // Kelvin-sign / Angstrom lowercase-length traps must not panic
        // decomposition slicing.
        let _ = plan("\u{212a} vs axum and tokio", Mode::Deep);
        let _ = plan("\u{212b} and B", Mode::Deep);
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
