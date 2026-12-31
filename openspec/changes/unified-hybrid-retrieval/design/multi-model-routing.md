# 複数モデル・自動選択
要件 R04/R05 / 依存: 検索基盤、モデル管理、資源制御。

生成LLM・チャット・要約・クエリ生成モデルは対象外。推論は埋め込みと関連性再ランキングのみ。軽量コアに必須ML依存を追加しない。高負荷推論は任意ローカルワーカーとし、軽量 staticモデルのcore組込はサイズ/MSRV測定後に判断。
公式候補: Model2Vec-rs（静的/疎埋め込み）、FastEmbed-rs（ONNX推論・埋め込み/再ランキング）、Candle（Rust推論候補）。Semble公式はTree-sitter + blink-code-16M-int8 + Shimmer + RRFを説明しているため比較ベースとする。既存設計のPotion Code等は別の候補であって現行Sembleの既定と断定しない。BGE-M3、E5、Qwen3、CodeRankEmbedおよびrerankerの実際の対応モデル・CPU速度・ライセンスは未検証。SPLADE/ColBERTは資源消費を別比較しP2。Tantivy/USearchも候補で、SQLite FTS5/trigram・完全ベクトル走査の既存/単純な基準から比較する。
manifest: model_id, artifact_sha256, tokenizer_sha256, format, runtime_version, dimension, similarity, normalization, query/doc prefix, pooling, quantization, language/domain, license, disk_bytes, memory_estimate。fingerprintで別索引とし異なる空間のスコアを直接融合しない。
ルーティング表: exact/error/path→lexical; natural code→code model; 日本語・混合→multilingual + lexical; 複数種→許可されたドメイン別retrieverをRRFで統合; precision→上位30候補だけrerank（期限内）。最初の候補は固定ルール、閾値と重みは評価セットで決定、モデル選択理由・不足能力を応答へ記録。モデルが未導入/メモリ不足なら明示的にlexicalへ縮退、外部APIへの推論フォールバック禁止。
モデル取得は管理CLIで明示承認、ハッシュ検証、ライセンス記録。遅延ロード、同fingerprint共有、非使用時アンロード、並列推論上限・バッチ最大件数、期限に従う。モデルと索引の世代を一括切替し旧版へrollback。オフラインでは取得しない。

## 受入
exactがモデル不要、モデル不在/不正hash/次元違いの拒否、日英混合品質、異モデル融合の順序安定、同時ロード単一化、変更中の旧世代整合性、p95・ピークRSS・disk measured。
