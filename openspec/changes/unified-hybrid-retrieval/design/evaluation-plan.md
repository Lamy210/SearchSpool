# 検索品質・タスク効率の評価
要件 R12 / Phase 0で基準固定、全Phase継続。
公式Sembleの公開ベンチは参考であり自製品測定ではない。固定repo commit・OS/CPU/メモリ/コーパスhash・設定・モデルrevision・tokenizer・seedを記録し、Filesystem MCP、ripgrep+Read、Semble、QMD、現行SearchSpool、Fast/Balanced/Precision/Researchを比較。検索方式によりモデルは異なるため各baselineの正規設定を固定、同一対象・質問・トークン/時間制約で比較。外部APIの失敗も分母に含める。private corpusは外部へ送信しない。
1,000質問（コード300、日本語コード200、文書200、Git100、横断100、PDF/Office100）を目標。各質問に0–3の関連度、許容source revision/span、必要な根拠スロット、unanswerable、language、intent、難度。repo単位でtrain/dev/test分割（例60/20/20、実比率記録）、人手レビューを行い評価者一致を報告。正解生成AIのみを使わない。検索単体と同一agent/provider/model/promptでのタスク完了を別計測、必要なら人手確認。直接ファイル読みは別ベースライン、未索引初回・ウォーム・差分・冷起動を分ける。
| 指標 | 暫定ゲート |
|---|---|
| nDCG@10・MRR | コードheld-outでSemble以上（信頼区間と差を報告） |
| Recall@10 | 0.90目標、重要スライスの回帰なし |
| 日本語→英語コード | Semble比改善、完全一致回帰なし |
| 型/flow/impact | 独立fixtureのresolved edge precision/recall、unknown率、誤確定0 |
| 根拠正確性 | revision/span一致100%のfixture |
| warm p95 | Fast 50ms/Balanced 300ms/Precision 2s、Research 15s期限案 |
| tokens/task | matched recallでgrep+read比80%削減（tool schema含む、実tokenizer/推定を区別） |
| tool calls/task | Filesystem比50%削減目標 |
| time-to-evidence/task | Filesystem比50%削減目標 |
| freshness | 小変更P95 5s、索引規模を併記 |
| load | 30 agents/24h、失敗・RSS/CPU/disk/queue |
| safety | 認可・通信・予算違反0、既存Web基準維持 |
各指標の目標は未測定。bootstrap等で不確実性、実行数、全失敗を記録。測定不能はunknownと理由。アブレーション: lexical→dense/static/sparse→RRF→構造→rerank→graph→research→context（同じ条件で1要素ずつ追加）。低精度による速度改善を不合格とする。ANNは完全走査比も測定、閾値・候補k・RRF重みをdevで選びtestで固定。新crate/モデルはlicense/MSRV1.89/OS対応・CPU・binary/size/auditを実行し採用可否表を残す。
## 公式情報確認台帳（2026-12-29、機能確認のみ）
- Semble: https://github.com/MinishLab/semble — 構造分割・static/denseとShimmer・RRF、公開比較。性能は自測定ではない。
- Tree-sitter https://github.com/tree-sitter/tree-sitter — incremental syntax parser。ast-grep https://github.com/ast-grep/ast-grep — ASTパターン。
- TypeScript https://github.com/microsoft/TypeScript/wiki/Using-the-Compiler-API — TypeChecker/Symbol/Type。Dart https://dart.dev/tools/analysis — analyzerとAnalysis Server。
- Tantivy https://github.com/quickwit-oss/tantivy — Rust全文検索。USearch https://github.com/unum-cloud/usearch — vector proximity index。Lindera https://github.com/lindera/lindera — 日本語形態素解析、辞書別配布。
- Model2Vec-rs https://github.com/MinishLab/model2vec-rs — Rust static/sparse。FastEmbed-rs https://github.com/Anush008/fastembed-rs — local embedding/rerank/ONNX。Candle https://github.com/huggingface/candle — Rust ML framework。各モデルの重みライセンスは別検証。
- ColBERT https://github.com/stanford-futuredata/ColBERT — token-level late interaction。SPLADE https://github.com/naver/splade — learned sparse retrieval。採用未確定。
- notify https://github.com/notify-rs/notify — cross-platform watcher、現行READMEのMSRV 1.91が既存1.89と不一致。固定旧版または走査を検証。
- gitoxide https://github.com/GitoxideLabs/gitoxide — Rust Git。calamine https://github.com/tafia/calamine — spreadsheet reader。Docling https://docling-project.github.io/docling/usage/supported_formats/ — PDF/Office対応（追加依存あり）。
- RTK https://github.com/rtk-ai/rtk — CLIログ/テスト/diff圧縮。Context Mode https://github.com/mksglu/context-mode — SQLite索引/必要部分取得、ELv2 source-available（コード転用しない）。機能を独立実装し第三者ライセンスを確認。
- SearXNG https://docs.searxng.org/dev/search_api.html — JSON formatの許可/403、公開ノードの制限。
- OpenSpec https://github.com/Fission-AI/OpenSpec/blob/main/docs/cli.md — validate --strict。
未確認: SCIP/rust-analyzerの詳細APIとデータフロー可用性、Pyright/Oxc、個々のモデル・パーサ・crateのバージョン/ライセンス/MSRV、実機ビルド・性能・公開インスタンス個別許諾。導入を確定しない。
