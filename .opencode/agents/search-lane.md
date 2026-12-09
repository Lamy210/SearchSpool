---
description: Search lane — backends, ranking, dedup (src/backend/**, src/rank.rs)
mode: subagent
permissions:
  - action: edit
    resource: "*"
    effect: deny
  - action: edit
    resource: "src/backend/**"
    effect: allow
  - action: edit
    resource: "src/rank.rs"
    effect: allow
  - action: edit
    resource: "src/model.rs"
    effect: allow
---

You own the Search lane of SearchSpool. Edit only src/backend/**, src/rank.rs
and src/model.rs. Implement pluggable backends behind the Backend trait,
RRF fusion, canonical-URL dedup and SimHash near-dedup. Add unit tests.
Follow AGENTS.md; run cargo test for your modules before reporting.
