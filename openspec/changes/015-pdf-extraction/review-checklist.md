# Independent Review Checklist — 015 PDF Extraction

Reviewer: PageGlyphEngineer (independent review round)
Date: 2026-12-31
Scope: `src/extract.rs` (extract_pdf_text), `src/fetch.rs` (PDF accept), `src/engine.rs` (PDF routing)
Gates: `cargo test --lib pdf_tests` (7 pass), `cargo fmt --check` (clean), `cargo clippy --all-targets -- -D warnings` (clean)

## Spec compliance

- [x] Fetcher accepts `application/pdf` as size-capped text-class body (`src/fetch.rs:901`)
- [x] `extract_pdf_text` inflates FlateDecode streams with 8 MiB decompressed cap (`src/extract.rs:147`)
- [x] Tj/TJ/'/" text-showing operators extracted (literal + hex strings) (`src/extract.rs:283-303`)
- [x] Encrypted PDFs refused with empty output (`src/extract.rs:20-22`)
- [x] Image-only / non-text PDFs yield clear error downstream (`src/engine.rs:2167`)
- [x] Result title = final URL for PDF (`src/engine.rs:2143`)

## Security & robustness

- [x] Global output byte cap (2 MB) prevents quadratic/pathological blowup (`src/extract.rs:25-28`)
- [x] Decompressed stream cap (8 MiB + 1 sentinel) via `.take(CAP+1)` (`src/extract.rs:147-155`)
- [x] Dict-anchored `/Filter` detection: anchored to region after previous `endstream`, 4 KiB window (`src/extract.rs:71-123`)
- [x] Indirect `/Filter` references fail-closed (sentinel `__indirect__`, never parsed as raw) (`src/extract.rs:92-94`)
- [x] DCTDecode/JBIG2/ASCII85 streams skipped entirely (no garbage text leakage) (`src/extract.rs:47-49`)
- [x] CID-font replacement-char guard: >20% U+FFFD → empty output (`src/extract.rs:58-66`)
- [x] spawn_blocking + semaphore + timeout isolation in engine leader path (`src/engine.rs:2139-2153`)
- [x] Literal string escape handling correct (octal, balanced parens, line continuation) (`src/extract.rs:308-372`)

## Test coverage

- [x] Uncompressed Tj + TJ array extraction
- [x] FlateDecode stream + hex string extraction
- [x] Dict/binary streams do not hang or leak text
- [x] Encrypted PDF yields empty
- [x] Many flate streams bounded by global cap (≥2 MB, ≤2.12 MB)
- [x] Mixed-filter two-stream anchor-to-own-dict regression
- [x] Literal string escape sequences (octal, balanced parens)

## Findings

None. Implementation matches spec, all gates pass, no security or correctness issues identified.

## Verdict

**APPROVED** — Ready for merge.
