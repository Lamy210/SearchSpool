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
