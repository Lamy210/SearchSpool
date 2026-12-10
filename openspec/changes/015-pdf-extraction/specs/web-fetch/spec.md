## ADDED Requirements

### Requirement: PDF text extraction

The fetcher SHALL accept `application/pdf` as a size-capped text-class body (bytes untouched). `extract_pdf_text` SHALL inflate FlateDecode streams (decompressed cap 8 MiB) and extract Tj/TJ text-showing strings (literal + hex); encrypted PDFs and image-only PDFs (no text layer; no OCR) SHALL fail with a clear error. Result title SHALL be the final URL.

#### Scenario: Text-layer PDF extracts; image-only PDF errors

- **WHEN** a PDF with a text layer is fetched via web_fetch
- **THEN** extracted text SHALL be returned; an image-only PDF SHALL produce a clear error instead of garbage.
