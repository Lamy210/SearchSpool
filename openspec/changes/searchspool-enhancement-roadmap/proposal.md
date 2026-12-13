# Proposal: SearchSpool Enhancement Roadmap

## Summary
SearchSpoolを単なるWeb検索MCPサーバーから、AIエージェント向けの軽量・低コスト・高精度な統合検索・情報取得基盤へ発展させるための中長期ロードマップ。

## Motivation
- 001-poc で基本機能は実証済みだが、実運用に必要な信頼性・品質・管理機能が不足
- DDG上流ブロック、SearXNGレート制限など外部依存の脆弱性が顕在化
- 複数エージェントの並列利用における公平性・キャッシュ共有・予算管理が未実装
- 開発者向け専門検索（バージョン別ドキュメント、GitHub Issues等）が競合(Context7/Tavily)に対して劣位

## Scope
### P0: 信頼性・基本品質の確立
- SearXNG連携強化（エンジン単位の状態管理・出典保持・自動選択）
- 検索バックエンドの予算管理・レート制限・Circuit Breaker
- 出典・鮮度管理・バージョン適合性の検証
- 検索品質ゲート・並列負荷試験

### P1: 開発者向け検索基盤
- Local Docs Index（SQLite FTS5、バージョン別文書管理）
- GitHub・技術情報検索の強化
- Batch Fetch・Search & Fetch・サイト探索
- Research Session・エージェント間根拠共有

### P2: 高度な検索・情報取得
- ハイブリッド検索・再ランキング
- ブラウザ・OCR Worker（オプション）
- Semantic Cache・ナレッジ管理

## Out of Scope
- マルチテナント・外部向けAPI（将来的な拡張候補）
- 重量級ML推論（コアプロセスに含めない）

## Dependencies
- 001-poc の完了（pending: 1タスク）
- ローカルSearXNGインスタンス（localhost:8888 稼働中）
- lefthook品質ゲート（Fail-Closed検証済み）

## Risks
- SearXNG内部エンジンの不安定性 → Circuit Breaker + フォールバックで緩和
- Local Docs Indexのストレージ増大 → 保持期間・容量制限で制御
