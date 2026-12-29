# 自動索引・容量管理
要件 R06 / 依存: ワークスペース認可・世代カタログ・scheduler。

CLIで明示登録したルートのみ再帰検出、深さ16・最大100リポジトリ/登録rootを暫定上限とし、越境symlink/未許可submodule/秘密ファイル/生成物を除外。発見と索引許可は別; 登録ポリシー auto_index=true の場合だけ範囲内で自動索引。設定を doctor で表示（秘密値なし）。Git worktree・nested repo の識別は canonical root + worktree ID。Git ignoreと独自denyを適用。未追跡ファイルは許可設定で扱う。
状態: discovered→queued→lexical_ready→semantic_ready、failed/stale/evicted。初回は語彙結果を先に返しsemantic不足を明示。ファイル変更イベントはヒントとし500ms集約、stat/hash/revision再照合、overflow後のfull reconcileで削除・改名も処理。notify公式READMEの現行MSRVは1.91と記載; 現行Rust 1.89に適合する固定版の検証または定期走査を選ぶ（MSRVを黙って上げない）。
優先順位: active query > current project updates > idle scan、workspace公平キュー、背景同時2件。継続失敗は指数backoff。index 10GiB、model 10GiB、inactive 30日を初期提案とし別予算。実使用量はSQLite/WAL/FTS/ANN/一時世代/モデル/worker spoolを計測。新規構築前に容量予約、超過なら未使用の再構築可能索引をLRUで整理。原本・設定・評価・証拠の無断削除は禁止。active/pinned/lease世代は削除不可、足りなければ作業を停止し状態通知。旧世代の遅延GC・不完全世代復旧・再構築は親設計の原子公開を利用。
索引のpolicy_revisionを変更時に無効化し、削除・認可取消のtombstoneを返却前に再確認。Webキャッシュは既存のTTL/予算とは別で管理。

## 受入
10kファイルfixture・小変更のP95 5秒は暫定目標。watcher欠落、rename/delete、root取消、disk full、30並列、モデル切替中、リース中eviction拒否、クラッシュ再開を検証。
