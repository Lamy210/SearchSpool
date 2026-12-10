use crate::model::{Category, SearchResult};
use crate::urlutil::canonicalize;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Scored {
    pub result: SearchResult,
    pub score: f64,
}

/// Index family of a backend `source` string, for diminishing-returns
/// fusion (change 007). Unknown sources return None and are never
/// diminished (bench fixtures, future backends keep plain RRF).
pub fn source_family(source: &str) -> Option<&'static str> {
    let s = source;
    if s.starts_with("searxng") {
        Some("searxng")
    } else if s.starts_with("brave") {
        Some("brave")
    } else if s.starts_with("tavily") {
        Some("tavily")
    } else if s.starts_with("ddg") {
        Some("ddg")
    } else if s.starts_with("github-api") {
        Some("github")
    } else if s.starts_with("crates-api") {
        Some("crates")
    } else if s.starts_with("npm-api") {
        Some("npm")
    } else if s.starts_with("hex-api") {
        Some("hex")
    } else if s.starts_with("pypi-api") {
        Some("pypi")
    } else if s.starts_with("osv-api") {
        Some("osv")
    } else if s.starts_with("arxiv-api") {
        Some("arxiv")
    } else if s.starts_with("openalex-api") {
        Some("openalex")
    } else if s.starts_with("llms-txt") {
        Some("llms")
    } else if s.starts_with("openapi") {
        Some("openapi")
    } else if s.starts_with("mwmbl") {
        Some("mwmbl")
    } else if s.starts_with("mojeek") {
        Some("mojeek")
    } else if s.starts_with("marginalia") {
        Some("marginalia")
    } else if s.starts_with("local-cache") {
        Some("local")
    } else {
        None
    }
}

/// Per-hit fusion weight by hit source + category intent.
/// Official APIs are boosted inside their own category; the local
/// cache list is demoted (its snippets are second-hand by construction).
pub fn list_weight(source: &str, category: Category) -> f64 {
    let fam = source_family(source);
    match category {
        Category::Packages if matches!(fam, Some("crates" | "npm" | "pypi" | "hex" | "github")) => {
            1.25
        }
        Category::Github if fam == Some("github") => 1.3,
        Category::Papers if matches!(fam, Some("arxiv" | "openalex")) => 1.2,
        Category::Docs if matches!(fam, Some("llms" | "openapi")) => 1.2,
        _ if fam == Some("local") => 0.7,
        _ => 1.0,
    }
}

/// Intent-dependent MMR lambda (diversity tradeoff): version-pinned
/// and precision-shaped intents favour relevance; exploratory general
/// search keeps more diversity.
pub fn mmr_lambda(category: Category, version_pinned: bool) -> f64 {
    if version_pinned {
        0.9
    } else {
        match category {
            Category::Papers | Category::Packages | Category::Github => 0.85,
            Category::Docs | Category::General => 0.7,
        }
    }
}

/// Reciprocal Rank Fusion across per-backend ranked lists.
/// score = sum over lists of 1 / (k + rank), rank is 1-based. k=60 default
/// (Cormack et al.). Duplicate canonical URLs merge; the longest snippet
/// wins so merged hits keep the most informative text.
pub fn rrf_fuse(lists: &[Vec<SearchResult>], k: f64) -> Vec<Scored> {
    rrf_fuse_weighted(lists, k, Category::General, true)
}

/// Weighted RRF (change 007): per-hit source/category weights plus
/// diminishing returns when the SAME canonical hit is contributed by
/// multiple lists from one known index family (agreement inside a
/// family is weaker evidence than independent agreement — planner
/// subqueries against one backend produce exactly that pattern, with
/// already-fused mixed-source lists where per-hit source is the only
/// honest signal). Hits with merged provenance (`a+b` sources created
/// by an inner fusion) get weight 1.0 and no diminishing: their family
/// is genuinely mixed. `plain=true` reproduces legacy equal-weight RRF
/// exactly (used by `rrf_fuse`, whose behavior is preserved).
pub fn rrf_fuse_weighted(
    lists: &[Vec<SearchResult>],
    k: f64,
    category: Category,
    plain: bool,
) -> Vec<Scored> {
    let mut map: HashMap<String, Scored> = HashMap::new();
    // Per-canonical-key count of past contributions per family.
    let mut fam_counts: HashMap<String, HashMap<&'static str, usize>> = HashMap::new();
    for list in lists {
        for (i, hit) in list.iter().enumerate() {
            let key = canonicalize(&hit.url);
            let (fam, mut w) = if plain || hit.source.contains('+') {
                (None, 1.0)
            } else {
                (
                    source_family(&hit.source),
                    list_weight(&hit.source, category),
                )
            };
            if let Some(f) = fam {
                let cnt = fam_counts
                    .entry(key.clone())
                    .or_default()
                    .entry(f)
                    .or_insert(0);
                if *cnt > 0 {
                    w *= (0.5f64).powi(*cnt as i32).max(0.25);
                }
                *cnt += 1;
            }
            let add = w / (k + (i as f64) + 1.0);
            match map.get_mut(&key) {
                Some(s) => {
                    s.score += add;
                    if hit.snippet.len() > s.result.snippet.len() {
                        s.result.snippet = hit.snippet.clone();
                    }
                    if s.result.title.is_empty() {
                        s.result.title = hit.title.clone();
                    }
                    if !s.result.source.contains(&hit.source) {
                        s.result.source = format!("{}+{}", s.result.source, hit.source);
                    }
                }
                None => {
                    let mut h = hit.clone();
                    h.url = key.clone();
                    map.insert(
                        key,
                        Scored {
                            result: h,
                            score: add,
                        },
                    );
                }
            }
        }
    }
    let mut v: Vec<Scored> = map.into_values().collect();
    // Deterministic tie-break (score desc, then canonical URL asc):
    // HashMap iteration order must never leak into ranking output.
    v.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.result.url.cmp(&b.result.url))
    });
    v
}

/// Small deterministic authority boost for well-known technical sources.
/// Multiplicative factor; applied after RRF so cross-backend agreement
/// still dominates.
pub fn authority_boost(domain: &str, category: Category) -> f64 {
    let d = domain.to_ascii_lowercase();
    let known_dev = [
        "github.com",
        "docs.rs",
        "developer.mozilla.org",
        "learn.microsoft.com",
        "docs.python.org",
        "doc.rust-lang.org",
        "developer.android.com",
        "kubernetes.io",
        "go.dev",
        "nodejs.org",
        "crates.io",
        "pypi.org",
        "npmjs.com",
        "hex.pm",
        "osv.dev",
        "pub.dev",
        "arxiv.org",
        "www.rfc-editor.org",
        "en.wikipedia.org",
        "ja.wikipedia.org",
        "wikipedia.org",
    ];
    let mut b = 1.0;
    if known_dev
        .iter()
        .any(|k| d == *k || d.ends_with(&format!(".{k}")))
    {
        b *= 1.15;
    }
    if d.starts_with("docs.") || d.contains(".docs.") {
        b *= 1.10;
    }
    match category {
        Category::Github if d == "github.com" || d.ends_with(".github.com") => b *= 1.35,
        Category::Docs if b > 1.0 => b *= 1.20,
        Category::Papers if d.contains("arxiv") || d.ends_with(".edu") || d.ends_with(".ac.jp") => {
            b *= 1.35
        }
        Category::Packages
            if ["crates.io", "pypi.org", "npmjs.com", "pkg.go.dev"]
                .iter()
                .any(|k| d == *k || d.ends_with(&format!(".{k}"))) =>
        {
            b *= 1.35
        }
        _ => {}
    }
    if d.ends_with(".gov") || d.ends_with(".go.jp") {
        b *= 1.10;
    }
    b
}

/// FNV-1a 64-bit, deterministic across runs/platforms (unlike DefaultHasher).
pub fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Tokens for SimHash: word tokens plus CJK char bigrams (no tokenizer dep).
pub fn sim_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let is_cjk = |c: char| {
        ('\u{4e00}'..='\u{9fff}').contains(&c)
            || ('\u{3040}'..='\u{30ff}').contains(&c)
            || ('\u{ac00}'..='\u{d7af}').contains(&c)
    };
    let mut prev_cjk: Option<char> = None;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if is_cjk(c) {
                if let Some(p) = prev_cjk {
                    out.push(format!("{p}{c}"));
                }
                prev_cjk = Some(c);
                word.push(c);
            } else {
                prev_cjk = None;
                word.push(c.to_ascii_lowercase());
            }
        } else {
            if word.len() >= 3 {
                out.push(std::mem::take(&mut word));
            } else {
                word.clear();
            }
            prev_cjk = None;
        }
    }
    if word.len() >= 3 {
        out.push(word);
    }
    out
}

pub fn simhash(text: &str) -> u64 {
    let mut v = [0i32; 64];
    for tok in sim_tokens(text) {
        let h = fnv1a(&tok);
        for (i, bit) in v.iter_mut().enumerate() {
            if (h >> i) & 1 == 1 {
                *bit += 1;
            } else {
                *bit -= 1;
            }
        }
    }
    let mut out: u64 = 0;
    for (i, bit) in v.iter().enumerate() {
        if *bit >= 0 {
            out |= 1u64 << i;
        }
    }
    out
}

pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

fn shingle_set(text: &str) -> std::collections::HashSet<String> {
    sim_tokens(text).into_iter().collect()
}

pub fn jaccard(
    a: &std::collections::HashSet<String>,
    b: &std::collections::HashSet<String>,
) -> f64 {
    if a.is_empty() && b.is_empty() {
        // No tokens: similarity unknown — do NOT treat as duplicates
        // (empty texts hash identically and would false-drop).
        return 0.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let inter = a.intersection(b).count() as f64;
    let union = a.union(b).count() as f64;
    inter / union
}

/// Greedy near-duplicate removal: SimHash Hamming <= max_dist is only a
/// *candidate*; the hit is dropped only if token Jaccard >= 0.8 confirms it.
pub fn dedup_near(mut scored: Vec<Scored>, max_dist: u32) -> Vec<Scored> {
    let mut kept: Vec<(u64, std::collections::HashSet<String>, Scored)> = Vec::new();
    scored.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.result.url.cmp(&b.result.url))
    });
    for s in scored {
        let text = format!("{} {}", s.result.title, s.result.snippet);
        let h = simhash(&text);
        let shingles = shingle_set(&text);
        let is_dup = kept
            .iter()
            .any(|(kh, ks, _)| hamming(*kh, h) <= max_dist && jaccard(ks, &shingles) >= 0.8);
        if is_dup {
            continue;
        }
        kept.push((h, shingles, s));
    }
    kept.into_iter().map(|(_, _, s)| s).collect()
}

/// MMR selection (Carbonell & Goldstein 1998): greedily pick the hit that
/// maximizes lambda*relevance - (1-lambda)*max similarity to already-picked
/// hits. Relevance is min-max normalized fused score; similarity is token
/// Jaccard. lambda=1.0 degenerates to pure relevance order.
pub fn mmr_select(scored: Vec<Scored>, lambda: f64, limit: usize) -> Vec<Scored> {
    if scored.is_empty() || limit == 0 {
        return vec![];
    }
    let max_score = scored
        .iter()
        .map(|s| s.score)
        .fold(0.0f64, f64::max)
        .max(f64::EPSILON);
    let mut pool: Vec<(Scored, std::collections::HashSet<String>)> = scored
        .into_iter()
        .map(|s| {
            let sh = shingle_set(&format!("{} {}", s.result.title, s.result.snippet));
            (s, sh)
        })
        .collect();
    let mut picked: Vec<Scored> = Vec::new();
    let mut picked_shingles: Vec<std::collections::HashSet<String>> = Vec::new();
    while !pool.is_empty() && picked.len() < limit {
        let mut best_idx = 0usize;
        let mut best_val = f64::NEG_INFINITY;
        for (i, (cand, sh)) in pool.iter().enumerate() {
            let rel = cand.score / max_score;
            let sim = picked_shingles
                .iter()
                .map(|p| jaccard(p, sh))
                .fold(0.0f64, f64::max);
            let v = lambda * rel - (1.0 - lambda) * sim;
            if v > best_val {
                best_val = v;
                best_idx = i;
            }
        }
        let (s, sh) = pool.remove(best_idx);
        picked_shingles.push(sh);
        picked.push(s);
    }
    picked
}

/// Extract a version like `1.75`, `v2.0.1`, `1.2.x` from a query, if any.
pub fn query_version(query: &str) -> Option<String> {
    for tok in query.split(|c: char| !(c.is_alphanumeric() || c == '.' || c == 'x')) {
        let t = tok.trim_start_matches(['v', 'V']);
        let parts: Vec<&str> = t.split('.').collect();
        if parts.len() >= 2
            && parts.len() <= 3
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == 'x'))
            && parts[0].chars().all(|c| c.is_ascii_digit())
        {
            return Some(t.to_string());
        }
    }
    None
}

fn has_other_major_version(hay: &str, major: &str) -> bool {
    hay.split(|c: char| !(c.is_alphanumeric() || c == '.'))
        .any(|tok| {
            let tok = tok.trim_start_matches('v');
            let ps: Vec<&str> = tok.split('.').collect();
            ps.len() >= 2
                && ps[0].chars().all(|c| c.is_ascii_digit())
                && !ps[0].is_empty()
                && ps[0] != major
        })
}

fn version_factor_for(version: Option<&str>, title: &str, url: &str) -> f64 {
    let v = version.unwrap_or("");
    if v.is_empty() {
        return 1.0;
    }
    let v = v.trim().trim_start_matches(['v', 'V']);
    if v.is_empty() {
        return 1.0;
    }
    let hay = format!("{title} {url}").to_lowercase();
    if hay.contains(&v.to_lowercase()) {
        1.25
    } else if has_other_major_version(&hay, v.split('.').next().unwrap_or("")) {
        0.80
    } else {
        1.0
    }
}

fn version_factor(query: &str, title: &str, url: &str) -> f64 {
    version_factor_for(query_version(query).as_deref(), title, url)
}

/// Query router (P2): infer a category from the query itself when the
/// caller did not pick one. Explicit user category always wins; this only
/// fills `General`. Version-pinned and docs-shaped queries route to Docs
/// (enabling the version-match boost), code-host queries to Github, etc.
pub fn infer_category(query: &str, doc_version: Option<&str>) -> Category {
    let q = query.to_lowercase();
    if q.contains("site:github.com") || q.contains("github.com") {
        return Category::Github;
    }
    if q.contains("arxiv")
        || q.contains("doi.org")
        || q.contains("papers")
        || q.contains("paper ")
        || q.ends_with(" paper")
    {
        return Category::Papers;
    }
    if q.contains("crates.io")
        || q.contains("pypi.org")
        || q.contains("npmjs.com")
        || q.contains("pkg.go.dev")
        || q.contains("hex.pm")
    {
        return Category::Packages;
    }
    // Token signals route to Packages even without a domain — placed
    // before the generic docs-word check below.
    let toks: Vec<&str> = q.split(|c: char| !c.is_alphanumeric()).collect();
    if toks.iter().any(|t| matches!(*t, "npm" | "pypi" | "crates")) {
        return Category::Packages;
    }
    if doc_version.map(|v| !v.trim().is_empty()).unwrap_or(false) {
        return Category::Docs;
    }
    if query_version(query).is_some()
        || q.split(|c: char| !c.is_alphanumeric())
            .any(|w| w == "docs" || w == "documentation" || w == "api")
    {
        return Category::Docs;
    }
    Category::General
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum ScriptLang {
    Ja,
    En,
    Other,
    Unknown,
}

pub fn script_lang(text: &str) -> ScriptLang {
    let mut kana = 0usize;
    let mut han = 0usize;
    let mut latin = 0usize;
    let mut hangul = 0usize;
    let mut total = 0usize;
    for c in text.chars() {
        if !c.is_alphabetic() {
            continue;
        }
        total += 1;
        if ('\u{3040}'..='\u{30ff}').contains(&c) {
            kana += 1;
        } else if ('\u{4e00}'..='\u{9fff}').contains(&c) {
            han += 1;
        } else if ('\u{ac00}'..='\u{d7af}').contains(&c) {
            hangul += 1;
        } else if c.is_ascii_alphabetic() {
            latin += 1;
        }
    }
    if total < 4 {
        return ScriptLang::Unknown;
    }
    if kana > 0 {
        ScriptLang::Ja
    } else if hangul > total / 2 {
        ScriptLang::Other
    } else if latin > total / 2 {
        ScriptLang::En
    } else if han > 0 {
        ScriptLang::Ja // Han-only is ambiguous ja/zh; treat neutrally via caller
    } else {
        ScriptLang::Unknown
    }
}

fn language_factor(query: &str, title: &str, snippet: &str) -> f64 {
    let q = script_lang(query);
    if q == ScriptLang::Unknown {
        return 1.0;
    }
    let d = script_lang(&format!("{title} {snippet}"));
    if d == ScriptLang::Unknown {
        return 1.0;
    }
    if q == d {
        1.15
    } else if q == ScriptLang::Ja || d == ScriptLang::Ja {
        // Cross-language technical queries often legitimately want the other
        // language's official docs: keep the penalty tiny.
        0.95
    } else {
        0.85
    }
}

/// Cap results per domain early in the list (first pass), then fill with the
/// remaining hits in score order. Simple diversitypressure without MMR's
/// embedding cost.
pub fn cap_per_domain(scored: Vec<Scored>, cap: usize) -> Vec<Scored> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut first = Vec::new();
    let mut rest = Vec::new();
    for s in scored {
        let d = s.result.domain();
        let c = counts.entry(d).or_insert(0);
        if *c < cap {
            *c += 1;
            first.push(s);
        } else {
            rest.push(s);
        }
    }
    // Interleave rest after the first pass only if first is a prefix-ish set:
    // append rest at the end, preserving their relative order.
    first.extend(rest);
    first
}

/// Full ranking pipeline used by the engine:
/// RRF (k=60) -> capped signal multipliers (authority / version / language)
/// -> SimHash+Jaccard dedup -> MMR (intent lambda, see mmr_lambda) over the top candidates
/// -> per-domain cap safety net.
pub fn rank_results(lists: &[Vec<SearchResult>], category: Category) -> Vec<SearchResult> {
    rank_results_for_query(lists, category, "")
}

pub fn rank_results_for_query(
    lists: &[Vec<SearchResult>],
    category: Category,
    query: &str,
) -> Vec<SearchResult> {
    rank_results_for_query_version(lists, category, query, None)
}

pub fn rank_results_for_query_version(
    lists: &[Vec<SearchResult>],
    category: Category,
    query: &str,
    doc_version: Option<&str>,
) -> Vec<SearchResult> {
    let mut fused = rrf_fuse_weighted(lists, 60.0, category, false);
    for s in &mut fused {
        s.score *= authority_boost(&s.result.domain(), category);
        s.score *= match doc_version {
            Some(v) if !v.trim().is_empty() => {
                version_factor_for(Some(v), &s.result.title, &s.result.url)
            }
            _ => version_factor(query, &s.result.title, &s.result.url),
        };
        s.score *= language_factor(query, &s.result.title, &s.result.snippet);
    }
    let deduped = dedup_near(fused, 3);
    let (head, tail) = if deduped.len() > 30 {
        deduped.split_at(30)
    } else {
        (&deduped[..], &[][..])
    };
    let lambda = mmr_lambda(
        category,
        doc_version.map(|v| !v.trim().is_empty()).unwrap_or(false)
            || query_version(query).is_some(),
    );
    let mut selected = mmr_select(head.to_vec(), lambda, 30);
    selected.extend(tail.iter().cloned());
    let capped = cap_per_domain(selected, 3);
    capped.into_iter().map(|s| s.result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hit(url: &str, title: &str, snippet: &str, src: &str) -> SearchResult {
        SearchResult::new(url, title, snippet, src)
    }
    #[test]
    fn weighted_rrf_family_diminishing_and_official_boost() {
        // Same-family agreement counts less than independent agreement:
        // A from two searxng lists vs B from brave+tavily (equal weights).
        let a1 = vec![hit("https://a.example/1", "A", "x", "searxng")];
        let a2 = vec![hit("https://a.example/1", "A", "x", "searxng")];
        let b1 = vec![hit("https://b.example/2", "B", "x", "brave")];
        let b2 = vec![hit("https://b.example/2", "B", "x", "tavily")];
        let fused = rrf_fuse_weighted(&[a1, a2, b1, b2], 60.0, Category::General, false);
        assert_eq!(fused[0].result.url, "https://b.example/2", "{fused:?}");
        // Official-API boost inside its category: crates hit at rank 2
        // outranks a generic web hit at rank 1 in Packages.
        let web = vec![hit("https://blog.example/post", "P", "x", "searxng")];
        let reg = vec![
            hit("https://crates.io/crates/other", "O", "x", "crates-api"),
            hit("https://crates.io/crates/serde", "S", "x", "crates-api"),
        ];
        let fused = rrf_fuse_weighted(&[web, reg], 60.0, Category::Packages, false);
        let serde_pos = fused
            .iter()
            .position(|s| s.result.url.contains("serde"))
            .unwrap();
        let blog_pos = fused
            .iter()
            .position(|s| s.result.url.contains("blog.example"))
            .unwrap();
        assert!(serde_pos < blog_pos, "{fused:?}");
        // Plain mode reproduces legacy equal-weight order (blog rank1 wins).
        let fused_plain = rrf_fuse_weighted(
            &[
                vec![hit("https://blog.example/post", "P", "x", "searxng")],
                vec![
                    hit("https://crates.io/crates/other", "O", "x", "crates-api"),
                    hit("https://crates.io/crates/serde", "S", "x", "crates-api"),
                ],
            ],
            60.0,
            Category::Packages,
            true,
        );
        assert_eq!(fused_plain[0].result.url, "https://blog.example/post");
        // Unknown sources: never diminished, weight 1.
        assert_eq!(source_family("A"), None);
        assert_eq!(list_weight("A", Category::Packages), 1.0);
        assert_eq!(list_weight("local-cache", Category::General), 0.7);
    }
    #[test]
    fn rrf_fuse_preserves_legacy_plain_behavior_with_known_sources() {
        // B1 regression: rrf_fuse must stay equal-weight legacy RRF even
        // for known sources (no family diminishing, no local demotion).
        let a1 = vec![hit("https://a.example/1", "A", "x", "searxng")];
        let a2 = vec![hit("https://a.example/1", "A", "x", "searxng")];
        let b1 = vec![hit("https://b.example/2", "B", "x", "local-cache")];
        let fused = rrf_fuse(&[a1, a2, b1], 60.0);
        // A gets 2 full contributions (2/61) > B (1/61): legacy order.
        assert_eq!(fused[0].result.url, "https://a.example/1", "{fused:?}");
        assert!((fused[0].score - 2.0 / 61.0).abs() < 1e-12);
    }
    #[test]
    fn merged_source_hits_get_no_boost_or_diminishing() {
        // B2: planner-fused lists carry merged provenance ("a+b");
        // those hits must neither receive the official boost nor be
        // diminished — weight is exactly legacy 1/(k+rank).
        let web = vec![hit("https://blog.example/post", "P", "x", "searxng")];
        let mixed = vec![
            hit(
                "https://crates.io/crates/other",
                "O",
                "x",
                "crates-api+searxng",
            ),
            hit(
                "https://crates.io/crates/serde",
                "S",
                "x",
                "searxng+crates-api",
            ),
        ];
        let fused = rrf_fuse_weighted(&[web, mixed], 60.0, Category::Packages, false);
        // No 1.25 boost: blog rank-1 (1/61) still beats serde rank-2 (1/62).
        assert_eq!(
            fused[0].result.url, "https://blog.example/post",
            "{fused:?}"
        );
    }
    #[test]
    fn mmr_lambda_by_intent() {
        assert_eq!(mmr_lambda(Category::Docs, true), 0.9);
        assert_eq!(mmr_lambda(Category::Papers, false), 0.85);
        assert_eq!(mmr_lambda(Category::Packages, false), 0.85);
        assert_eq!(mmr_lambda(Category::Github, false), 0.85);
        assert_eq!(mmr_lambda(Category::General, false), 0.7);
        assert_eq!(mmr_lambda(Category::Docs, false), 0.7);
    }
    #[test]
    fn rrf_rewards_agreement() {
        let a = vec![
            hit("https://a.example/1", "A1", "one", "x"),
            hit("https://b.example/2", "B2", "two", "x"),
        ];
        let b = vec![
            hit(
                "https://B.example/2?utm_source=z",
                "B2",
                "two longer snippet",
                "y",
            ),
            hit("https://c.example/3", "C3", "three", "y"),
        ];
        let out = rrf_fuse(&[a, b], 60.0);
        assert_eq!(out.len(), 3);
        assert!(
            out[0].result.url.contains("b.example"),
            "agreed hit first: {:?}",
            out[0].result.url
        );
        assert_eq!(out[0].result.snippet, "two longer snippet");
    }
    #[test]
    fn simhash_close_texts_small_distance() {
        let h1 = simhash("rust async networking with tokio runtime performance guide");
        let h2 = simhash("rust async networking with tokio runtime performance guide");
        assert_eq!(h1, h2);
        let h3 = simhash("cooking recipes italian pasta tomato basil dinner");
        assert!(hamming(h1, h3) > 3);
    }
    #[test]
    fn dedup_drops_near_duplicates() {
        let s = vec![
            Scored {
                result: hit(
                    "https://a.example/1",
                    "Rust async guide",
                    "rust async networking with tokio runtime performance guide",
                    "x",
                ),
                score: 2.0,
            },
            Scored {
                result: hit(
                    "https://b.example/2",
                    "Rust async guide",
                    "rust async networking with tokio runtime performance guide",
                    "x",
                ),
                score: 1.0,
            },
            Scored {
                result: hit(
                    "https://c.example/3",
                    "Pasta recipe",
                    "cooking italian pasta tomato basil sauce dinner",
                    "x",
                ),
                score: 0.5,
            },
        ];
        let out = dedup_near(s, 3);
        assert_eq!(out.len(), 2);
    }
    #[test]
    fn router_infers_categories() {
        assert_eq!(
            infer_category("tokio site:github.com async", None),
            Category::Github
        );
        assert_eq!(
            infer_category("attention is all you need arxiv paper", None),
            Category::Papers
        );
        assert_eq!(
            infer_category("serde crates.io derive", None),
            Category::Packages
        );
        assert_eq!(
            infer_category("react npm package", None),
            Category::Packages
        );
        assert_eq!(
            infer_category("requests pypi library", None),
            Category::Packages
        );
        assert_eq!(
            infer_category("tokio 1.75 migration guide", None),
            Category::Docs
        );
        assert_eq!(infer_category("rust async docs", None), Category::Docs);
        assert_eq!(
            infer_category("tokio async runtime", None),
            Category::General
        );
        assert_eq!(infer_category("anything", Some("1.75")), Category::Docs);
    }

    #[test]
    fn version_override_boosts_matching_version() {
        let lists = vec![vec![
            SearchResult::new(
                "https://example.com/other",
                "Tokio 1.30 release notes",
                "changelog",
                "x",
            ),
            SearchResult::new("https://example.com/match", "Tokio 1.75 docs", "guide", "x"),
        ]];
        let out =
            rank_results_for_query_version(&lists, Category::Docs, "tokio migration", Some("1.75"));
        assert_eq!(out[0].url, "https://example.com/match", "{out:?}");
    }

    #[test]
    fn boost_github_for_github_category() {
        assert!(
            authority_boost("github.com", Category::Github)
                > authority_boost("github.com", Category::General)
        );
        assert!(authority_boost("docs.rs", Category::General) > 1.0);
    }
}
