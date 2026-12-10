# Change 008: Additional search engines (Mwmbl, Mojeek, Marginalia)

## Why

Change-005+ data: free web engines throttle/suspend from one egress
IP, and a single-index dependency (Brave via SearXNG) is a recall
risk. Independent-index keyless/keyed engines raise coverage without
paid mandatory APIs. Research: docs/research.md (2026-12-10 update).

## What changes

- Mwmbl v2 backend: anonymous JSON API, registered ONLY when
  `SEARCHSPOOL_ENABLE_MWMBl=1` (anonymous quota is 1,000 req/month/IP —
  operators opt in knowingly); optional `SEARCHSPOOL_MWMBl_API_KEY`.
  Bucket 1/s burst 1.
- Mojeek backend: keyed (`SEARCHSPOOL_MOJEEK_API_KEY`), off unless set.
  Startup-plan caching restriction (≤1h) documented; default search
  TTL is exactly 3600s.
- Marginalia backend: registered ONLY with the operator's own key
  (`SEARCHSPOOL_MARGINALIA_API_KEY`); the shared `public` test key is
  never shipped (quota + CC-BY-NC-SA result licence on free keys is
  the operator's licence decision, documented).
- All three are general-web backends in the adaptive chain (fast
  early-exit + deep fan-out), with per-name token buckets wired
  (mwmbl 1/s, mojeek 4/s, marginalia 2/s caps).
- Brave persistent-cache ToS tension documented (transient-only
  storage) as an operator-responsibility note; no behavior change.

## Non-goals

Google/Bing (dead APIs), DDG scraping (ToS), Startpage/Qwant (no
permitted API), YaCy/Common Crawl as search backends (architecture).
No key ever appears in backend names, traces, or error messages
(existing generic error mapping); keys are env-only.
