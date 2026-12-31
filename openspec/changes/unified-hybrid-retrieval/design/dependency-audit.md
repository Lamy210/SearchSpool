# 依存関係・モデル一次情報監査

要件 R04/R05 / タスク§0.4 の事前調査。AGENTS.md の verified-only-numbers 規則に従い、crates.io API・GitHub README・Hugging Face model card から取得した一次情報のみを記録する。取得日: 2026-12-30、取得者: 設計レビュー補助エージェント。

## 候補 crate

SearchSpool プロジェクト MSRV = **1.89** (AGENTS.md 規定) に対する適合性。

| crate | version | license | MSRV | 適合 | 用途 | 備考 |
|---|---|---|---|---|---|---|
| tantivy | 0.27.0 | MIT | 1.88 | ✅ | BM25/独自tokenizer | |
| usearch | 2.26.6 | Apache-2.0 | (none) | ✅ | HNSW ANN | |
| lindera | 7.5.0 | MIT | 1.89 | ✅ | 日本語形態素 | MSRV 境界 |
| lindera-ipadic | 7.5.0 | MIT | 1.89 | ✅ | 辞書 | |
| lindera-unidic | 7.5.0 | MIT | 1.89 | ✅ | 辞書 | |
| vibrato | 0.5.3 | MIT/Apache-2.0 | 1.88 | ✅ | MeCab互換CRF | MeCab代替 |
| mecab | 0.1.6 | MIT | (none) | ✅ | C++ MeCab binding | 外部C++依存 |
| fastembed | 8.1.2 | Apache-2.0 | 1.88 | ✅ | ONNX推論 | |
| model2vec-rs | 0.6.1 | MIT | 1.88 | ✅ | 静的埋め込み | crates.ioは non-standard 表示、LICENSEファイル実確認でMIT |
| candle-core | 0.11.1 | MIT/Apache-2.0 | (none) | ✅ | Rust推論 | |
| candle-nn | 0.11.1 | MIT/Apache-2.0 | (none) | ✅ | | |
| gix | 0.91.0 | MIT OR Apache-2.0 | **1.95** | ❌ +6 | Git履歴 | ライブラリ本体（gitoxide 0.62.0 は CLI umbrella で別 crate、同じく MSRV 1.95）。重大矛盾 |
| lopdf | 0.48.0 | MIT | 1.88 | ✅ | PDF | |
| pdf-extract | 0.12.1 | MIT | (none) | ✅ | PDF text | |
| quick-xml | 0.43.0 | MIT | 1.86 | ✅ | DOCX/PPTX | |
| calamine | 0.41.0 | MIT | 1.89 | ✅ | XLSX | MSRV 境界 |
| notify | 9.0.1 | CC0-1.0 | **1.91** | ❌ +2 | fs通知 | READMEに MSRV 1.91 明記、N/N-1/N-2方針 |
| sqlite-vec | 0.1.9 | MIT/Apache-2.0 | (none) | ✅ | vector | |
| tree-sitter | 0.27.3 | MIT | **1.90** | ❌ +1 | 構文解析 | |

## 候補モデル

| model | license | pipeline | 確認方法 | 状態 |
|---|---|---|---|---|
| BAAI/bge-m3 | MIT | sentence-similarity | HF model card (webfetch) | ✅ 一次確認済 |
| minishlab/blink-code-16M-int8 | MIT | feature-extraction | HF model card (webfetch) | ✅ 一次確認済、16M params / int8 |
| intfloat/multilingual-e5-large | MIT | feature-extraction | HF model card (webfetch) | ✅ 一次確認済。1024 dim / 512 token上限 / 0.6B params / query:・passage:プレフィックス必須 |
| BAAI/bge-reranker-v2-m3 | Apache-2.0 | text-classification | HF README frontmatter (curl) | ✅ 一次確認済。Cross Encoder再ランキング、fastembed-rs Reranking対応 |
| Qwen/Qwen3-Embedding-0.6B | Apache-2.0 | feature-extraction | HF model card (webfetch) | ✅ 一次確認済。1024 dim (MRL 32–1024) / 32k context / 0.6B / query側instruct推奨 (+1–5%) |
| minishlab/shimmer | MIT | (未確認) | HF README frontmatter (curl) | ✅ license一次確認済。model2vec-rs経由の対応可否は未検証 |
| jinaai/jina-embeddings-v2-base-code | Apache-2.0 | feature-extraction | HF README (curl) | ✅ 一次確認済。8192 seq (ALiBi、学習512→8k外挿) / JinaBert / fastembed-rs対応 |

参考: Alibaba-NLP/gte-Qwen2-1.5B-instruct も Apache-2.0 を一次確認（curl、本Changeの比較候補には未登録）。

## 日本語トークナイザー候補の所在

- **Lindera** (lindera 7.5.0): crates.io に存在、MSRV 1.89、MIT。✅ 第一候補。
- **vibrato** 0.5.3: MeCab互換CRF、MSRV 1.88、MIT/Apache-2.0。✅ 比較候補。
- **mecab** 0.1.6: C++ MeCab の Rust バインディング、MSRV 不明、MIT。△ 外部C++依存。
- **kuromoji-rs / sudachi-rs / kuromoji / sudachi / rs-mecab**: crates.io で NOT_FOUND。正式名が異なるまたは未公開。本PRの比較対象から除外。

## MSRV 矛盾の解消方針（2026-12-30 改訂）

SearchSpool MSRV 1.89。矛盾: gix 0.91.0 = 1.95 (+6) / notify 9.0.1 = 1.91 (+2) / tree-sitter 0.27.3 = 1.90 (+1)。

- **ビルド時**: `git-history` / `auto-index` / `codegraph` feature は既定 off。default ビルドは MSRV 1.89 を維持。
- **feature 有効時**: それぞれ Rust ≥1.95 / ≥1.91 / ≥1.90 が必要。1.89 toolchain では有効化不可（コンパイルエラーであり、実行時縮退ではない）。
- **実行時**: feature 込みでビルド済みでも、モデル/worker/資源不在時は明示縮退（既存設計どおり）。
- **ADR 第一候補**: feature 単位 MSRV（default 1.89 維持、feature ごとに最小 toolchain を明記）。default MSRV 引き上げは PoC 後に別 ADR で判断。
- **縮退パスを「既定の精度」にしない**: 行単位分割等を default ビルドの既定動作にすると、R02/R13 と nDCG 目標（Semble 以上）に衝突するため採用しない。縮退は feature 不在時の明示フォールバックに限定。
- gix の旧バージョンで MSRV ≤1.89 が可能かは未検証（PoC §0.4）。

### 個別対応
1. **gix (1.95, +6)**: `git-history` feature に紐付け。未導入時は `std::process::Command` で git CLI を呼び出す縮退パスを §5.1 に用意。
2. **notify (1.91, +2)**: `auto-index` feature に紐付け。未導入時は手動 stat polling（変更ヒントなし、定期走査）に縮退。
3. **tree-sitter (1.90, +1)**: `codegraph` feature に紐付け。未導入時は行単位分割（関数・クラス境界の抽出なし）に縮退。Rust 1.90 リリースでの自然解決も加味。

## fastembed-rs 対応状況（README 一次確認、2026-12-30）

- ONNX経路で対応: BAAI/bge-m3（dense+sparse+ColBERTを単一forwardで同時出力）、intfloat/multilingual-e5-large、jinaai/jina-embeddings-v2-base-code、BAAI/bge-reranker-v2-m3（Reranking）。
- Qwen/Qwen3-Embedding-0.6B: `qwen3` feature（candle backend）が必要で candle-core 0.11 を使用。監査済 candle-core 0.11.1 と一致。ビルド・MSRV は未検証。
- minishlab/shimmer: fastembed-rs README の対応一覧に不在。model2vec-rs 経由の対応可否は未検証。
- CPU実行対応。`AutoDevicePolicy::PreferCPU` で明示指定可能（既定の自動選択はmacOSでCoreMLを登録）。GPUは必須ではない（R05整合）。
- `Bgem3Model::BGEM3Q` は動的量子化のためバッチ構成でベクトルが僅かに変動する。索引の再現性・キャッシュキー設計では量子化方式を fingerprint に含めること。
- モデルは初回利用時に自動ダウンロードされキャッシュされる（FASTEMBED_CACHE_DIR / HF_HOME / HF_ENDPOINT / HF_TOKEN）。design.md の「CLI明示許可なしの自動取得禁止」を実装側でゲートする必要がある。

## モデル license 検証状況

候補7モデルの license は全て一次確認済（MIT または Apache-2.0）。license 面のブロッカーはなし。**採否は §0.4 PoC（性能・互換性・サイズ）後に確定**。

### 未検証項目（実装 PR §0.4 / PoC ブランチで実施）
- 各モデルの macOS ARM64 / Linux x64 動作、実測性能
- model2vec-rs の shimmer 対応可否
- Qwen3-Embedding-0.6B の `qwen3` feature ビルド検証
- ort（ONNX Runtime）のネイティブリンク、CPU backend 実測
- cargo audit（候補 crate 全体の脆弱性チェック）
- バイナリサイズ増加量（optional dependency 追加時）
- **辞書データライセンス**: lindera-ipadic/unidic の crate license（MIT）と IPADIC/UniDic の**辞書データライセンスは別物**。再配布・同梱条件を個別に確認
- **sqlite-vec 0.1.9 loadable extension**: rusqlite bundled での extension loading 可否、macOS ARM64 / Linux x64 でのロード経路
- **gix 旧バージョンの MSRV**: 0.91.0 以前に MSRV ≤1.89 のリリースが存在するか

## 採否記録

- 採用確定: なし（すべて §0.4 PoC 後の判断）
- 候補維持: tantivy, usearch, lindera, vibrato, fastembed, model2vec-rs, candle-core/nn, lopdf, pdf-extract, quick-xml, calamine, sqlite-vec
- 条件付き候補: gix (MSRV 1.95、git-history feature 既定 off + git CLI 縮退), notify (MSRV 1.91、auto-index feature 既定 off + stat polling 縮退), tree-sitter (MSRV 1.90、codegraph feature 既定 off + 行単位分割縮退)
- 除外: kuromoji-rs, sudachi-rs (crates.io 不在)
- ADR: 本表は §0.4 完了時に ADR-0018 として採否を確定する予定（ADR-0017 は extension-host-boundary に使用済み）
