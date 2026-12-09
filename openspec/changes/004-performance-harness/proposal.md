# Change 004: Performance harness (load / big-DB / task modes)

## Why

Post-merge performance validation needs repeatable harnesses beyond
the offline bench: concurrent distinct-query load, cold reads at
100MB+ cache scale, and an end-to-end agent-task measurement
(search → fetch top hit vs raw-fetch baseline).

## What changes

- `bench --load-agents N`: N concurrent cold distinct queries through
  the engine; latency percentiles over all attempts, failures counted.
- `bench --bigdb <MB>`: file-backed cache grown to target live size;
  cold get_page (L1 invalidated per read) p50/p95 + FTS timing.
- `bench --task <query>`: search + fetch-top-hit totals vs raw HTML
  token baseline; failures counted, never hidden.
- No production-path changes.
