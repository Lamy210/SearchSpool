-- Local documentation index schema (ADR-0008)
-- Used by src/local_docs.rs for offline/embedded docs search.

CREATE TABLE IF NOT EXISTS local_docs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL,
    doc_version TEXT,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    fetched_at TEXT NOT NULL,
    content_hash TEXT NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS local_docs_fts USING fts5(
    title, body,
    content='local_docs',
    content_rowid='id',
    tokenize='unicode61'
);

-- Triggers to keep FTS in sync with base table
CREATE TRIGGER IF NOT EXISTS local_docs_ai AFTER INSERT ON local_docs BEGIN
    INSERT INTO local_docs_fts(rowid, title, body)
    VALUES (new.id, new.title, new.body);
END;

CREATE TRIGGER IF NOT EXISTS local_docs_ad AFTER DELETE ON local_docs BEGIN
    INSERT INTO local_docs_fts(local_docs_fts, rowid, title, body)
    VALUES ('delete', old.id, old.title, old.body);
END;

CREATE TRIGGER IF NOT EXISTS local_docs_au AFTER UPDATE ON local_docs BEGIN
    INSERT INTO local_docs_fts(local_docs_fts, rowid, title, body)
    VALUES ('delete', old.id, old.title, old.body);
    INSERT INTO local_docs_fts(rowid, title, body)
    VALUES (new.id, new.title, new.body);
END;
