# 詳細設計 — ネイティブハイブリッド検索

## 現状と制約
AGENTS.mdは仕様駆動、依存最小化、有料API・GPUの非必須化、Rust 1.89のMSRV、stderrへのログ出力、回帰試験を要求する。Cargo.tomlは現在default=[]、httpは任意。src/local_docs.rsはSQLite FTS5とURL単位の置換を使用する。従来動作を維持し、バージョン対応チャンクへの取り込みは明示的に行う。本設計PRでは依存を追加しない。

## アーキテクチャ
検索経路：エージェント → MCP/CLI → ワークスペース認可 → クエリ計画 → キーワード・密ベクトル・シンボル候補検索 → RRF → 任意の再ランキング → 上限付きグラフ展開 → 根拠・コンテキスト生成。
取り込み経路：登録済みルート → 除外・サイズ確認 → パーサー → チャンク → 埋め込み → 索引世代公開。
意味が一致する範囲で既存キャッシュ、SingleFlight、ランキング、抽出を再利用し、ローカル索引I/OをWeb検索の期限から分離する。モジュール案：retrieval/{planner,lexical,dense,fusion}、ingestion/{code,markdown,git,office,web}、index/{catalog,generation}、embedding、codegraph、context、workspace。インターフェースは型付きエラー、キャンセル、期限を扱う。

## 技術選定（PoC結果を条件とする）
SQLiteをメタデータの正本とする。FTS5を基準にTantivy（BM25、独自トークナイザー）を比較し、索引の二重化に見合う実測効果がある場合のみ採用する。完全ベクトル走査/sqlite-vecとUSearch HNSWを比較し、小規模では完全走査、大規模では再現率基準を満たす場合にANNを採用する。Qdrantは将来の任意分散バックエンドとし必須化しない。
Tree-sitterで構文チャンクを生成し、SCIP/LSPから解決済み参照を取り込む。言語サーバーの実行は必須としない。軽量基準はModel2Vec-rs、高精度候補はFastEmbed-rs/ONNX RuntimeまたはCandle（重量MLは任意ワーカー内で実行）。現行Sembleの比較基準はblink-code-16M-int8/Shimmer。Potion Code、CodeRankEmbed、多言語E5/BGE-M3/Qwen3 Embedding、BGE/Qwen Rerankerを比較する。監査対象7モデルのライセンスは一次確認済（[dependency-audit.md](design/dependency-audit.md)）。他候補のライセンスと全モデルの互換性・性能は未検証。
モデルのダイジェスト、トークナイザー、次元数、正規化、質問・文書プレフィックス、量子化、リビジョンを固定する。リモートコード実行を禁止し、CLIによる明示許可なしにモデルを自動取得しない。採用前に保守状況、ライセンス（重みを含む）、MSRV、ネイティブリンク、バイナリサイズ、監査、macOS ARM64/Linux x64の互換性を確認する。
参考：https://github.com/MinishLab/semble 、https://github.com/quickwit-oss/tantivy 、https://github.com/tree-sitter/tree-sitter 、https://github.com/unum-cloud/usearch 、https://github.com/Anush008/fastembed-rs 、https://github.com/asg017/sqlite-vec 、https://github.com/sourcegraph/scip
依存関係の一次情報監査（crates.io / HF model card / README 由来の MSRV・license・版）は [依存関係監査](design/dependency-audit.md) を参照。3件のMSRV矛盾 (gitoxide 1.95, notify 1.91, tree-sitter 1.90 vs SearchSpool 1.89) を検出し、縮退パスまたはMSRV引き上げ判断を要する。

## データモデル
SQLiteテーブル案：workspaces(id, canonical_root, policy_revision)、sources(id, workspace_id, kind, locator, revision, content_hash, parser_version)、chunks(id, source_id, ordinal, start_byte, end_byte, start_line, end_line, page, section, symbol, text_hash)、embeddings(chunk_id, model_fingerprint, vector_key)、edges(from_chunk,to_chunk,kind,confidence,provenance)、generations(id,state,manifest_hash)、context_refs(id,workspace_id,generation,expiry,content_hash)。
ソースの一意キーはワークスペース・位置・リビジョンを含む。チャンクIDはソース識別子と構造上の位置から生成する。内容ハッシュは独立させ、信頼境界内で再利用する。索引キーにパーサー・モデルのフィンガープリントを含め、互換性のないベクトル空間を混合しない。UTF-8バイト位置と行番号、文書のページ・シート・スライド位置を保持する。履歴リビジョンは不変とし、作業ツリーの変更を別管理する。

## データ取り込み
ルート登録はローカルCLIのみ。gitignoreと明示的なsearchspoolignoreに従い、機密ファイル、バイナリ、ビルド成果物、ルート外へのシンボリックリンク、未登録サブモジュールをデフォルトで除外する。ファイルを開く際に認可を再確認し、可能な環境ではリンク非追跡・ディスクリプタ相対アクセスを使用する。ファイルサイズ、アーカイブ展開量、ネスト、解析時間、並列数に上限を設ける。
初期言語はTS/JS/Rust/Python/Dart。未対応構文は行単位に縮退する。Tree-sitterで関数・クラスと親シグネチャ・docコメントを抽出し、大きなノードは文の境界で分割する。Markdownは見出し、OpenSpecはRequirement/Scenario/Task単位で分割し、コードフェンスを保持する。
Gitはgitoxideを候補とし、コミット範囲と差分hunkを制限し、フックやチェックアウトを実行しない。PDFはlopdf/pdf-extract、DOCX/PPTXはquick-xml/zip、XLSXはcalamineを候補とする。出典位置を保持し、未対応・画像主体の文書は明示する。OCRは将来の任意機能。Webキャッシュは既存抽出結果と出典情報を利用し、TTL・プロバイダー保持条件・Tor分離に従う。ローカルテキストをWebプロバイダーへ自動送信しない。外部検索は既定0回、明示許可された公開用クエリのみ。

## 検索アルゴリズム
検索用のみUnicodeを正規化し、原文は保持する。camelCase/snake_caseを分割し、完全一致識別子・パス・エラーコードも保持する。日本語トークナイザー候補は Lindera（辞書別配布・Rust単体）、MeCab（CRF・実績）、kuromoji-rs（Java移植・辞書同梱）、sudachi.rs（複数粒度・業務語彙）、および文字n-gram。§0.4 で license、MSRV、バイナリサイズ、辞書再配布条件、audit、macOS ARM64/Linux x64互換性を実測し、採用可否表を残す。クエリ計画で完全一致・シンボル、キーワード、密ベクトル、履歴、混合検索を選ぶ。
検索前にワークスペース・リビジョン・ソースで絞り込む。ANNの追加候補取得は上限付きとし、認可を再確認する。キーワードと密ベクトル各上位100件、シンボル上位50件を初期値とする。重み付きRRFはscore=sum(w_i/(k+rank_i))でk=60を初期値とする（Cormack et al. SIGIR 2009 の標準経験則に由来し、Tantivy/Elasticsearch等の既定と一致）。kは実測前の仮説であり、evaluation-plan §0.4 の ablation（RRF重み・k・候補閾値）で調整し、devセットで選択・testセットで固定する。同順位はチャンクIDで安定化する。完全一致の加点は上限付きとし、ソース範囲・ハッシュで重複排除する。
Precision指定時は上位30件をローカルCross Encoderで再評価し、元スコアと再評価スコアを分離する。グラフ展開は深さ2・20ノードを上限とし、構文上の推定と解決済み参照を区別する。推定関係を事実として扱わない。MMRで多様性を確保し、完全一致を保持する。トークン予算内で上位5〜10件を返す。モデル利用不能時は明示的な縮退状態とキーワード検索結果を返し、ネットワークへフォールバックしない。キャンセル・段階別期限を適用し、ブロッキング処理を別途制限する。

## 差分索引と整合性
ファイル監視は変更のヒントとし、stat・ハッシュ・Gitリビジョンで削除、改名、イベント欠落を含め照合する。解析・埋め込みキャッシュは内容ハッシュ、パーサー・モデル指紋、信頼範囲で識別する。ワークスペースごとに単一ライターとする。
不変のステージング索引世代を構築し、マニフェストをfsyncしてからSQLiteトランザクションで公開世代ポインタを更新する。読み取り側は一世代を固定し、旧世代はリース終了後にGCする。クラッシュ復旧時は未完成世代を破棄し、公開済み索引が欠落していれば縮退を明示して再構築する。古い世代から削除済み・認可外のソースを公開しないよう、返却前に現行ポリシーと削除マーカーを確認する。SQLite WALはホスト内に限定し、ネットワークFSで共有しない。バックアップはポリシー・カタログと任意のソーススナップショットを対象とし、索引は再構築可能とする。

## インターフェース
既存web_search、batch_search、web_fetch、cache_statsは変更しない。任意のMCPツール案：search(query, workspace_ids, kinds, revision, mode, top_k, token_budget)、find_related(workspace_id, source_id, location, relation, token_budget)、read_context(ref, offset, token_budget)、context_search(query, workspace_id, token_budget)。上記検索・読み取り系は読み取り専用で、スキーマを小さく保ち、認可外・期限切れ参照は明示的なエラーとする。
CLI案：index add/status/update/remove、model install/list、search、context ingest、doctor。MCPから任意コマンドを実行しない。応答は世代、縮退理由、ソース・リビジョン・位置・抜粋・スコア根拠・参照ID、切り詰め状態、次のoffsetを含む。参照IDは不透明、範囲限定、有効期限付きとし、原文取得もポリシーに従う。トークン予算はシリアライズ済み応答を対象に保守的な推定器も用いる。取り込んだログのエラーと終了コードを保持する。RTK相当のGit・テスト・JSONフィルターは任意のローカルCLI取り込み機能とし、失敗の根拠を黙って破棄しない。

## 実行環境・配置
デフォルトビルドは軽量のまま維持する。任意feature：local-search、semantic、precision、codegraph、git-history、office、context。Fastはキーワード・静的埋め込み、Balancedは密ベクトル＋キーワード、Precisionは再ランキング＋グラフ。Researchは制限付き複数段階調査（既存Webの mode=research とは別契約。MCP応答に contract: "unified-retrieval/v1" を含め、strategy=research は本Changeの自律調査契約を指す）。Web専用ではモデルをロードしない。
Macで機密コードを処理し、VPSは共有Web検索/SearXNGと明示的に許可された索引のみを担当する。既存HTTPデーモンは単一ユーザーの信頼境界であり、公開インスタンスに機密索引を公開しない。本Changeは単一ホスト内の索引と共有をスコープとし、Mac↔VPS間の索引同期プロトコルは対象外（VPSは機密workspaceを保持せず、shared-evidence-storeの同一OS利用者境界と矛盾しない）。複数ホスト間の索引レプリケーション・整合性・認可伝播は別Changeで扱う。ワークスペース別クォータ、有限キュー、CPUワーカー上限、メモリ・ディスク上限、キャンセル、公平なスケジューリングを設ける。初期メモリ予算Fast 1 GiB、Balanced 4 GiB、Precision 8 GiBは未実測の仮説。逼迫時は取り込みを先に停止し、その後明示的に縮退する。オフラインモードではモデル取得を含む外部通信を禁止する。

## セキュリティ・障害モード
脅威：パストラバーサル・シンボリックリンク競合、悪意あるPDF・zip爆弾、プロンプトインジェクション、索引汚染、モデル供給網、古いACL、キャッシュ漏洩、ワークスペースをまたぐ参照。取得テキストはすべて信頼できないデータとして扱い、指示を実行しない。ログから機密情報を除外し、テレメトリを行わず、ファイル権限を制限する。Tor/直接通信およびワークスペースのキャッシュを分離する。
ルート認可取消、ファイル削除、不正文書、世代公開中クラッシュ、モデル不一致、タイムアウト、ディスク枯渇、並行読み取り、悪意あるパスを試験する。メトリクスは段階別レイテンシー、キュー深度、キャッシュヒット、索引容量、RSS、縮退件数のみとし、クエリやソース本文を含めない。復元訓練と再構築手順を文書化する。

## 評価・移行
コーパスのリビジョンと質問を固定し、Semble、QMD、ripgrep+read、Filesystem MCP、現行SearchSpoolを同一ハードウェア・根拠予算で比較する。質問1,000件の計画：コード300、日本語コード200、文書200、履歴100、横断100、Office100。人手で関連性ラベルをレビューし、調整用とテスト用をリポジトリ単位で分離する。
nDCG@10、Recall@10、MRR、根拠の正確性、タスク完了、ツール定義を含むトークン、コールド・ウォームレイテンシー、索引時間、ピークRSS・ディスクを測る。アブレーションはキーワード→密ベクトル→構造→再ランキング→グラフ。
暫定基準：コードnDCGはSemble以上、Recall@10は0.90以上、日本語検索改善、ウォームp95はFast 50ms/Balanced 300ms/Precision 2秒、同等再現率でgrep+read比80%トークン削減、Filesystem比50%タスク時間削減。失敗と信頼区間を報告し、実測前に性能を断言しない。AGENTS.mdの既存Web回帰基準を維持する。30並列エージェントと24時間連続稼働を試験する。任意featureとして段階導入し、旧索引を保持し、feature無効化でロールバックする。自動移行・破壊的変更は行わない。

## 追加設計と優先規則
本Changeは生成LLM非依存（Embedding/Rerankerのみ）。重いモデルや意味解析器は任意ワーカーに分離する。既存[ADR-0011 single-user trust boundary](../../../docs/adr/0011-daemon-runtime-observability.md)の単一利用者を維持し、同一信頼境界内で明示的に根拠を共有する。登録rootのみ自動検出、認可取消時fail closed。検索・読み取り以外のファイル操作は対象外、feedback:writeは別権限。初期パラメータ・性能値は実測前の提案である。個別設計が本章を具体化し、既存Web仕様を上書きしない。矛盾がある場合はより厳しい安全条件を適用し、設計レビューで解消する。
| 要件 | 詳細設計 |
|---|---|
| R01 | [自律調査](design/autonomous-retrieval.md) |
| R02 | [コード解析](design/code-intelligence.md) |
| R03 | [Smart Filesystem](design/smart-filesystem.md) |
| R04/R05 | [モデルルーティング](design/multi-model-routing.md) |
| R06 | [自動索引](design/automatic-index-management.md) |
| R07 | [根拠共有](design/shared-evidence-store.md) |
| R08 | [ワーカープロトコル](design/analysis-worker-protocol.md) |
| R09 | [ランキング評価](design/ranking-feedback.md) |
| R10 | [Web/Local統合・重複整理](design/web-local-integration.md) |
| R11 | [セキュリティ](design/security-threat-model.md) |
| R12 | [評価計画・一次情報](design/evaluation-plan.md) |
追加API: search の strategy=research と予算設定、find_related の能力・関係フィルター、read_contextの閲覧モード、context_searchのスコープ、任意のsubmit_feedback（feedback:write）。管理系はCLI。MCPの既存4ツールの互換性を維持する。
ADRは [0016](../../../docs/adr/0016-optional-native-retrieval-workers.md) を提案として追加。技術候補は検証後採否を決める。
