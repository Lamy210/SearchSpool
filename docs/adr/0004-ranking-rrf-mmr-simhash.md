# ADR-0004: Ranking — RRF + capped signals + SimHash/Jaccard dedup + MMR

Status: accepted. Date: 2026-12-10.

## Decision

Pipeline: per-backend lists (+ local FTS list) → RRF (k=60) →
multiplicative capped signals (authority domains, version match
×1.25/wrong-major ×0.80, language match ×1.15/×0.95 cross-lingual) →
near-dedup (SimHash Hamming ≤3 as *candidate*, confirmed by token
Jaccard ≥0.80) → MMR selection (λ=0.7 over top-30, Jaccard similarity)
→ per-domain cap (3) fill. Undated results are never recency-penalised.

## Rationale

Backend scores are incommensurable (SearXNG engine scores vs Brave
ranks); RRF needs no normalisation/training data. MMR evidence is thin
(five-user pilot) — λ is a sweep parameter on the P1 golden set, not a
literature constant. Signal magnitudes are labelled PoC priors in code
and must be re-tuned or removed based on ablation results.
