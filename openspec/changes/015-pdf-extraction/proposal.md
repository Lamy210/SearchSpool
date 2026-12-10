# Change 015: PDF text extraction (no OCR)

## Why

web_fetch rejects PDFs today ("unsupported content type"), yet PDFs
are a primary vehicle for papers/specs/docs this tool targets.
Text-layer PDFs with standard encodings extract best-effort without new heavyweight deps (CID-font garbage is rejected by a replacement-char guard; encrypted PDFs refused).

## What changes

- Fetcher accepts `application/pdf` as a text-class body (still
  size-capped; bytes pass through untouched).
- `extract::extract_pdf_text`: scans content streams, inflates
  FlateDecode (flate2, already in the tree transitively via
  reqwest/gzip — promoted to a direct dep with audit), extracts
  Tj/TJ/'/" text-showing strings (literal + hex). Decompressed cap
  8 MiB. No OCR: image-only PDFs yield a clear error.
- web_fetch leader routes PDF content-types to the extractor;
  result title = final URL (existing non-HTML convention).

## Non-goals

OCR, layout-perfect reading order for multi-column PDFs, PDF/DOCX
generation, encrypted PDFs (clear error).
