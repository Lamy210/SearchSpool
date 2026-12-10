# Change 014: Opt-in PRF expansion + golden family attribution

## Why

Ranking research (docs/research.md) ranks pseudo-relevance feedback
as a deep-mode-only experiment: classic RM3-style expansion from
top snippets costs no extra index, but blind PRF risks topic drift
and our golden windows are upstream-throttled, so benefit is
unverifiable live today. Ship it opt-in (default off) with honest
labeling; measure provider/family hit attribution in the golden
runner so future quality work is evidence-driven.

## What changes

- `SEARCHSPOOL_PRF=1` (default off): in Balanced/Deep/Research, one
  extra fan-out with an RM3-lite expansion query built from the
  preliminary top-3 hits (frequent non-stopword terms, query terms
  excluded). Expansion failure never fails the search. Trace marker
  `prf:extra_fanout`.
- Golden runner: per-source-family hit attribution in the summary
  (`family_hits=[...]`) crediting the first matching result's source,
  so Unique Relevant / provider-quality analyses have data.

## Non-goals

Default-on PRF (unmeasured benefit); learned rerankers (tract MSRV
conflict documented); changing denominators anywhere.
