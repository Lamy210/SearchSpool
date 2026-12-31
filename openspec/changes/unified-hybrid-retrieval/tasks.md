# 実装タスク（依存順）

全項目未完了。設計レビュー後に小さい実装PRへ分ける。依存タスクの受入を満たすまでは後続を開始しない。安全試験・文書・性能測定は各タスクに含め、最終だけに先送りしない。

## 0. 現状・評価・安全境界
- [ ] 0.0 (Gate) 本OpenSpecの設計レビュー・アーキテクチャ承認を取得する。未承認の場合は§1以降の実装PRに着手しない。依存: なし。
- [ ] 0.1 (R12; 0.0) 既存OpenSpec/ADRの対応表と未解決の番号ずれをレビューし、重複実装を排除する。参照: design/web-local-integration.md。
- [ ] 0.2 (R12; 0.1) 固定baseline・1,000問の段階的データセット、human qrels、train/dev/test、指標・ハードウェア・失敗分母を確定。
- [ ] 0.3 (R11; 0.1) workspace/認可/通信/worker脅威モデルを承認、セキュリティfixtureを作成。
- [ ] 0.4 (R04/R08; 0.2,0.3) crate/モデル/辞書ライセンス、MSRV、サイズ、OS/arch、audit、SBOM、hash、採否ADRを検証。

## 1. Semble非依存の検索基盤
- [ ] 1.1 (R11/R14; 0.3) CLI root登録・認可・除外・quota・安全open、越境試験。
- [ ] 1.2 (R06/R14/R15; 1.1) 版付きsource/chunk catalog、非破壊local_docs import、generation・tombstone・crash recovery。
- [ ] 1.3 (R02/R10; 1.2) Tree-sitter関数/クラス、Markdown/OpenSpec、exact identifier/日本語tokenization。
- [ ] 1.4 (R04/R13; 0.2,1.3) FTS5/trigram基準とTantivy比較、完全vector scanとANN比較。
- [ ] 1.5 (R05/R08/R13; 0.4,1.1) 任意worker handshake/cancel/isolation、model manifest・静的/dense推論、offline。
- [ ] 1.6 (R04/R13; 1.2–1.5) RRF・dedup・MMR・bounded output・MCP search、明示縮退。
- [ ] 1.7 (R12/R18; 1.6) Semble比較、Web回帰、精度/速度/メモリ測定。合格後Phase2へ。

## 2. 検索精度とモデル選択
- [ ] 2.1 (R04; 1.7) モデル自動選択、fingerprint別索引、lazy load/evict/batch、モデル切替rollback。
- [ ] 2.2 (R04; 2.1) Cross Encoder再ランキング、日英横断評価、SPLADE/ColBERT等はablationで採否判定。

## 3. 高度コード解析
- [ ] 3.1 (R02; 1.3,1.5,1.6) L2 SCIP/LSP import、シンボル・出典・確信度、find_related。
- [ ] 3.2 (R02; 3.1) TypeScript worker L3型解決・L4限定CFG/def-use、影響探索、unknown。
- [ ] 3.3 (R02; 3.2) Rust/Dart workerの能力別PoC、動的関係・未対応言語での縮退。

## 4. 自律調査
- [ ] 4.1 (R01; 2.2,3.1) planner再利用、スロット・visited・予算予約・終了理由・部分結果。
- [ ] 4.2 (R01/R02; 4.1,3.2) 変更影響調査、multi-hop、根拠不足、外部通信許可フィルター、キャンセル試験。

## 5. 横断検索・読み取り
- [ ] 5.1 (R10/R16; 1.2,1.3) Git commit/hunk/複数repo/版、OpenSpec紐付け。
- [ ] 5.2 (R10/R16; 1.5,1.2) PDF・DOCX/XLSX/PPTX座標、サイズ/展開制限、画像PDFは明示。
- [ ] 5.3 (R10/R16; 4.1,5.1) 既存Web/section cache/版・鮮度を統合、Tor/通信ポリシーを維持。SearXNG配置・公開registry・永続予算は別Changeを先行条件とし、未実装時は外部既定禁止。
- [ ] 5.4 (R03/R17; 1.6,3.1,5.1) read_contextモード、複数参照、差分・outline、exact provenance、全量再取得。
- [ ] 5.5 (R03/R12/R17; 5.2–5.4) Filesystem/ripgrep/QMD比較、ツール数・総所要時間・トークン。

## 6. 共有・自動運用・改善
- [ ] 6.1 (R07; 1.1,1.2,5.4) opaque ref、scope credentials・bundle/grants/expiry/revoke、世代pin、単一利用者境界レビュー。
- [ ] 6.2 (R07; 6.1) shared cache/singleflight、read_context/context_search、reuse・force_full、ログとRTK相当の決定的フィルター。
- [ ] 6.3 (R06; 1.2,2.1) 許可root discovery、lazy/watcher/reconcile、priority/fair queue、disk reservation/eviction/doctor。notify MSRV対応を確認。
- [ ] 6.4 (R09; 0.2,6.1) 明示評価・分離権限・保存/削除、重み探索、held-out gate、承認後publish/rollback。
- [ ] 6.5 (R08/R11; 1.5,6.3) feature/worker配布、metrics、backup/rebuild/restore、資源制限、回帰。

## 7. リリース前
- [ ] 7.1 (R12; 4.2,5.5,6.2–6.5) 評価計画の全対象とablation、結果・信頼区間・失敗・未達公開。
- [ ] 7.2 (R11; 7.1) 認可・TOCTOU・通信漏れ・worker sandbox・block/予算、disk full・crash・30 agents/24h soak。
- [ ] 7.3 (R18; 7.2) cargo fmt --check、cargo clippy --all-targets -- -D warnings、cargo test、cargo run --release -- bench、cargo audit、feature/platform matrix、既存Web回帰。
- [ ] 7.4 (7.3) OpenSpec strict再検証、実装PR単位のアーキテクチャ再確認、リリース承認。実装・マージは別PR。（設計承認は§0.0で実施済みであること。）
