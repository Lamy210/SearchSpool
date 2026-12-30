# Design: SearchSpool Enhancement Roadmap

## Architecture Principles
- コア: Rust + Tokio（既存維持）
- データ: SQLite WAL + FTS5 + zstd
- 汎用検索: SearXNG（ローカルセルフホスト）
- 専門検索: 公式API + 専門バックエンド
- 重量級処理: オプションWorker（別プロセス）
- 監視: Prometheus Exporter

## Key Design Decisions

### ADR-0007: SearXNG Engine-Level State Management
SearXNGの検索エンジン単位で状態（レート制限・エラー率・応答時間）を管理し、
動的にルーティング重みを調整する。単一のバケットではなくエンジン別の
Circuit Breakerを採用。

### ADR-0008: Local Docs Index Storage
SQLite FTS5を初期採用。Tantivy/Linderaは実測比較後に採否判断。
ドキュメントはチャンク単位で保存し、バージョン・ライセンスメタデータを付与。

#### Schema Definition (v1)
```sql
CREATE TABLE IF NOT EXISTS local_docs(
    id TEXT PRIMARY KEY,          -- content-derived key (blake3 of source_path + mtime)
    source_path TEXT NOT NULL,    -- original file path or URL
    title TEXT NOT NULL,
    content_text TEXT NOT NULL,   -- extracted plain text (chunked if >2KB)
    raw_hash BLOB NOT NULL,       -- blake3 hash for dedup/change detection
    ingested_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    metadata_json TEXT            -- optional frontmatter/tags/version
);
CREATE VIRTUAL TABLE IF NOT EXISTS local_docs_fts USING fts5(
    id UNINDEXED, title, content_text,
    tokenize='unicode61'         -- CJK-aware; trigram reserved for web cache
);
```
Webキャッシュ(`pages`)とはライフサイクル・責務が異なるため別テーブルとする。

### ADR-0009: Agent Fairness Model
プロジェクト単位の検索プロファイル + タスク単位の予算トークン。
公平なキューイングはMoka L2キャッシュ + singleflight で実現。
Research Sessionは一時ディレクトリにエビデンスバンドルとして保存。

## Security Considerations
- SSRF/DNS Rebinding対策の維持
- APIキーの外部送信防止
- キャッシュ汚染の防止（Provider別分離）
- Workerの権限・ネットワーク分離

## Performance Targets
| Metric | Target |
|---|---|
| Fast search P95 | < 2s |
| Deep search P95 | < 10s |
| Success rate (healthy upstream) | > 95% |
| Official docs Hit@10 | > 90% |
| Concurrent agents | > 30 sessions |
| Idle RSS | < 30MB |
