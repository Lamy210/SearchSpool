# ADR-0016: ネイティブ統合検索と任意解析ワーカー
Status: proposed. Date: 2026-12-29.

## 背景
既存[ADR-0001 軽量Rust・stdio](0001-rust-rmcp-single-binary.md)、[ADR-0003 SQLite/trigram](0003-cache-sqlite-wal-fts5-trigram.md)、[ADR-0011 単一ユーザー](0011-daemon-runtime-observability.md)を維持しながら、Semble非依存の高精度ローカル検索と根拠共有を実現する。既存006/014はdense/learned rerankerをWeb側の非目標としており、enhancement-roadmapは重量MLのコア組込を除外している。

## 提案
SQLiteを正本、既存FTSと単純vector scanを測定基準とし、Tantivy/ANNは実測価値がある場合のみ任意採用。重大な解析・重い埋め込み/再ランキングは署名・ハッシュ検証された任意ローカルworkerに分離する。生成LLM・外部推論・GPUを必須化しない。検索ルール・構造グラフ・出典による予算付き自律調査を行う。既存Web tools/transport/default featureは維持し、ローカル機能にのみ追加する。同一OS利用者と明示許可されたscope内で共有し、マルチテナントは対象外。技術確定はPoC/レビュー後。

## 代替案
全機能をcoreに静的組込（サイズ・MSRV・ライセンス・資源負荷）、外部OSSアプリSDKを必須化（導入・更新・運用負担）、リモート検索DB/LLM（機密・費用・可用性）。いずれも初期必須構成にはしない。

## 影響・採否ゲート
IPC/索引世代/権限が複雑化するため、隔離が検証できなければ高度解析を無効にする。モデル/依存ライセンスと実機測定、既存Web回帰、安全試験を必須とする。旧ADRを改変せず、採用時に正式決定を記録。
詳細: [OpenSpec design](../../openspec/changes/unified-hybrid-retrieval/design.md)。
